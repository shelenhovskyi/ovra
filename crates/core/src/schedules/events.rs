//! Event schedules (ADR 0017, amended 2026-12-02): instead of a time, a
//! run starts when a check fails on an open pull request the person
//! opened, or when an open issue has a label they named. Ovra looks with
//! the person's `gh`, only reading, every few minutes while scheduled
//! tasks are on, and longer after a failed look. What it read goes to the
//! agent as untrusted context after the person's prompt.

use super::{Run, bad, change, lock, run};
use crate::Core;
use crate::pr::DEFAULT_REMOTE;
use crate::protocol::context::{ContextItem, ContextWhat};
use crate::protocol::pr::CheckState;
use crate::protocol::schedules::{
    RunOutcome, Schedule, ScheduleDraft, ScheduleEvent, ScheduleKind, SchedulesEvent,
};

type Result<T> = std::result::Result<T, crate::protocol::ProtocolError>;

/// How often Ovra looks at GitHub for one event schedule.
pub(super) const LOOK_MS: u64 = 5 * 60 * 1000;
/// The longest wait after looks that failed.
const MAX_WAIT_MS: u64 = 60 * 60 * 1000;
/// Events one schedule remembers.
const MAX_SEEN: usize = 200;
const MAX_LABEL_CHARS: usize = 50;

/// An event draft as it is kept. A label is one GitHub label, given to
/// `gh` as one value: no comma (it would be several) and nothing it could
/// read as an option. An issue's text is anyone's: research only. An
/// event's text comes from GitHub, so its runs never start at Bypass.
pub(super) fn checked(
    name: String,
    on: ScheduleEvent,
    draft: ScheduleDraft,
) -> Result<ScheduleDraft> {
    if draft.bypass {
        return Err(bad(
            "Bypass is for schedules at set times: an event's text comes from GitHub",
        ));
    }
    let on = match on {
        ScheduleEvent::ChecksFailed => ScheduleEvent::ChecksFailed,
        ScheduleEvent::IssueLabeled { label } => {
            let label = label.trim().to_owned();
            let bad_char = |c: char| c == ',' || c == '"' || c.is_control();
            if label.is_empty()
                || label.chars().count() > MAX_LABEL_CHARS
                || label.starts_with('-')
                || label.chars().any(bad_char)
            {
                return Err(bad(
                    "name one label of up to 50 characters, without commas or quotes",
                ));
            }
            if draft.kind != ScheduleKind::Research {
                return Err(bad(
                    "a schedule on an issue's label can only start research: anyone may write an issue",
                ));
            }
            ScheduleEvent::IssueLabeled { label }
        }
    };
    Ok(ScheduleDraft {
        name,
        when: None,
        on: Some(on),
        ..draft
    })
}

/// Reading an event's text may fail this often before it is given up.
const READ_TRIES: u32 = 3;

/// What one event schedule's looks remember besides `Schedule::seen`.
#[derive(Debug, Default)]
pub(super) struct Memory {
    /// Events a run started for or that were given up: kept here too, so
    /// that one whose record failed to save is not started again.
    handled: std::collections::BTreeSet<String>,
    /// Failed reads of an event's text, by event.
    unread: std::collections::BTreeMap<String, u32>,
}

/// One event: its key in `Schedule::seen` and how to read its text.
struct Found {
    key: String,
    what: Source,
}

enum Source {
    Issue(u64),
    Check {
        pr: u64,
        repo: String,
        name: String,
        url: Option<String>,
        run: u64,
    },
}

/// What GitHub shows now for `on`, oldest first.
async fn found(core: &Core, schedule: &Schedule, on: &ScheduleEvent) -> Result<Vec<Found>> {
    let root = core.root(&schedule.project)?;
    let forge = core.forge();
    let remote = DEFAULT_REMOTE.to_owned();
    Ok(match on {
        ScheduleEvent::ChecksFailed => {
            let mut pulls = forge.my_pulls(root, remote).await?;
            pulls.sort_by_key(|p| p.number);
            pulls
                .into_iter()
                .filter_map(|pull| {
                    // Until every check finished, the failed run's log
                    // cannot be read yet: the next look sees it.
                    if pull.checks.iter().any(|c| c.state == CheckState::Pending) {
                        return None;
                    }
                    // A check with a log: what the run is for.
                    let check = pull
                        .checks
                        .into_iter()
                        .find(|c| c.state == CheckState::Failed && c.run.is_some())?;
                    Some(Found {
                        key: format!("pr#{}@{}", pull.number, pull.head),
                        what: Source::Check {
                            pr: pull.number,
                            repo: pull.repo,
                            name: check.name,
                            url: check.url,
                            run: check.run?,
                        },
                    })
                })
                .collect()
        }
        ScheduleEvent::IssueLabeled { label } => {
            let issues = forge.issues(root, remote, Some(label.clone())).await?;
            let mut found: Vec<_> = issues
                .into_iter()
                .map(|i| Found {
                    key: format!("issue#{}", i.number),
                    what: Source::Issue(i.number),
                })
                .collect();
            // `gh` lists newest first.
            found.reverse();
            found
        }
    })
}

/// The event's text, as `@#` would have read it, inside Ovra's note.
async fn context(
    core: &Core,
    schedule: &Schedule,
    what: &Source,
) -> Result<crate::context::Context> {
    let root = core.root(&schedule.project)?;
    let forge = core.forge();
    let item = match what {
        Source::Issue(number) => {
            let issue = forge
                .issue(root, DEFAULT_REMOTE.to_owned(), *number)
                .await?;
            let issue = crate::pr::fit_issue(issue);
            ContextWhat::Issue {
                number: issue.number,
                title: issue.title,
                url: issue.url,
                text: issue.text,
                author: issue.author,
                comments: issue.comments,
            }
        }
        Source::Check {
            pr,
            repo,
            name,
            url,
            run,
        } => {
            let log = forge.failed_log(root, repo.clone(), *run).await?;
            ContextWhat::Check {
                pr: *pr,
                name: crate::pr::cut_end(name, crate::pr::MAX_TITLE).to_owned(),
                url: url.clone(),
                text: crate::pr::cut_start(&log, crate::pr::MAX_LOG).to_owned(),
            }
        }
    };
    let items = [ContextItem {
        what: item,
        confirmed: false,
    }];
    crate::context::event(core, &schedule.project, &items).await
}

/// Looks at GitHub for one due event schedule: the first look notes what
/// is there; later ones start a run for the oldest event not seen yet.
/// One run per look at most; a run that waits for a research place leaves
/// its event for the next look.
pub(super) async fn look(core: &Core, schedule: Schedule, now: u64) {
    let Some(on) = schedule.draft.on.clone() else {
        return;
    };
    let state = core.schedules();
    let events = match found(core, &schedule, &on).await {
        Ok(events) => events,
        Err(err) => {
            let fails = {
                let mut failures = lock(&state.failures);
                let fails = failures.entry(schedule.id.clone()).or_insert(0);
                *fails = fails.saturating_add(1);
                *fails
            };
            let wait = LOOK_MS.saturating_mul(1 << fails.min(4)).min(MAX_WAIT_MS);
            let message = format!("Could not read GitHub: {}", err.message);
            save(
                core,
                &schedule,
                Some(RunOutcome::Failed { message }),
                None,
                now + wait,
            );
            return;
        }
    };
    lock(&state.failures).remove(&schedule.id);
    let next = now + LOOK_MS;
    let Some(seen) = schedule.seen.clone() else {
        let keys = events.into_iter().map(|e| e.key).collect();
        save(core, &schedule, None, Some(keys), next);
        return;
    };
    let handled = |key: &String| {
        seen.contains(key)
            || lock(&state.events)
                .get(&schedule.id)
                .is_some_and(|m| m.handled.contains(key))
    };
    let Some(event) = events.into_iter().find(|e| !handled(&e.key)) else {
        save(core, &schedule, None, None, next);
        return;
    };
    let wait = |reason: String| {
        // The event stays for the next look.
        save(
            core,
            &schedule,
            Some(RunOutcome::Skipped { reason }),
            None,
            next,
        );
    };
    if let Some(reason) = super::last_run_holds(core, &schedule).await {
        return wait(reason.to_owned());
    }
    let outcome = if matches!(on, ScheduleEvent::IssueLabeled { .. })
        && schedule.draft.kind != ScheduleKind::Research
    {
        // Saved only as research; a changed settings file is refused.
        RunOutcome::Failed {
            message: "A schedule on an issue's label can only start research.".to_owned(),
        }
    } else {
        match context(core, &schedule, &event.what).await {
            Err(err) => {
                let tries = {
                    let mut memory = lock(&state.events);
                    let unread = &mut memory.entry(schedule.id.clone()).or_default().unread;
                    let tries = unread.entry(event.key.clone()).or_insert(0);
                    *tries += 1;
                    *tries
                };
                if tries < READ_TRIES {
                    return wait(format!("Could not read the event yet: {}", err.message));
                }
                RunOutcome::Failed {
                    message: err.message,
                }
            }
            Ok(context) => match run(core, &schedule, Some(context)).await {
                Run::Done(outcome) => outcome,
                Run::Busy(reason) => return wait(reason),
            },
        }
    };
    {
        let mut memory = lock(&state.events);
        let memory = memory.entry(schedule.id.clone()).or_default();
        memory.unread.remove(&event.key);
        memory.handled.insert(event.key.clone());
    }
    let mut seen = seen;
    seen.push(event.key);
    let over = seen.len().saturating_sub(MAX_SEEN);
    seen.drain(..over);
    save(core, &schedule, Some(outcome), Some(seen), next);
}

/// Keeps a look's result: the run's outcome, what was seen, the next look.
/// Tells clients only when the outcome or what was seen changed.
fn save(
    core: &Core,
    schedule: &Schedule,
    outcome: Option<RunOutcome>,
    seen: Option<Vec<String>>,
    next: u64,
) {
    let tell = outcome.is_some() || seen.is_some();
    let saved = change(core, |s| {
        if let Some(found) = s.schedules.iter_mut().find(|x| x.id == schedule.id) {
            // A backstop: changes wait for the firing lock this look holds.
            if found.draft != schedule.draft || found.seen != schedule.seen {
                return Ok(());
            }
            found.next_ms = Some(next);
            if let Some(seen) = seen {
                found.seen = Some(seen);
            }
            if let Some(outcome) = outcome {
                if let RunOutcome::Started { session } = &outcome {
                    found.last_session = Some(session.clone());
                }
                found.last = Some(crate::protocol::schedules::LastRun {
                    at_ms: crate::agents::now_ms(),
                    outcome,
                });
            }
        }
        Ok(())
    });
    if let Err(err) = saved {
        tracing::warn!(schedule = %schedule.id.0, "could not save an event schedule's look: {}", err.message);
    }
    if tell {
        core.emit(SchedulesEvent::Changed {
            project: Some(schedule.project.clone()),
        });
    }
}
