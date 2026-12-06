//! Check before Keep (ADR 0033, `docs/specs/coordinator-setup.md`): when
//! a part of a split task asks for review and the project's "Checks
//! before Keep" step names a template, its agent reads the part's own copy
//! as a second opinion does (`docs/specs/second-opinion.md`: a research
//! session, read-only, no web). What it found goes to the task's lead;
//! Ovra keeps the part's changes by itself only once it found nothing.

use super::{auto_keep, board, results, review};
use crate::Core;
use crate::agents::NewSession;
use crate::protocol::agents::{AgentStatus, MessageFrom, SessionId, SessionMode};
use crate::protocol::review::{ReviewId, ReviewState};

/// The longest answer the lead gets, in characters.
const MAX_ANSWER: usize = 4000;

/// The most changed files the checker is told of.
const MAX_FILES: usize = 100;

/// The answer that says it found nothing.
const NONE: &str = "No problems found";

/// A check that runs.
#[derive(Debug, Clone)]
pub(super) struct Running {
    /// The checker's session.
    session: SessionId,
    /// The part it reads.
    part: SessionId,
    template: String,
}

/// How a check ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Found {
    Nothing,
    /// Problems, or it could not finish: the person decides.
    Problems,
}

/// Starts the check of `entry`'s part, unless none is set, one runs or one
/// judged it since the part last worked.
pub(super) async fn start(core: &Core, entry: &review::Entry) {
    if entry.mode != SessionMode::Isolated || entry.state != ReviewState::Open {
        return;
    }
    let (task, name) = {
        let state = core.orchestration_state();
        let guard = state.lock();
        if guard.checkers.contains_key(&entry.id) || guard.checked.contains_key(&entry.id) {
            return;
        }
        let Some(task) = guard
            .tasks
            .iter()
            .find(|t| !t.solo && t.workers.iter().any(|w| w.session == entry.session))
        else {
            return;
        };
        let Some(worker) = task.workers.iter().find(|w| w.session == entry.session) else {
            return;
        };
        (task.id.clone(), worker.name.clone())
    };
    let Some(part) = crate::team::parts::for_check(core, &entry.project).await else {
        return;
    };
    let room = super::slots::capacity(core, &entry.project);
    if room.research_limit == 0 {
        // It would never run: the person decides, and the lead hears why.
        refused(
            core,
            entry,
            &name,
            "research agents are turned off in Settings",
        );
        return;
    }
    if room.research_working >= room.research_limit {
        // It starts when a research place frees ([`on_status`]).
        return;
    }
    if let Some(why) = part.fell_back.clone() {
        board::record(core, &task, why);
    }
    let started = async {
        let (dir, worker) = super::review_folder(core, &entry.project, &entry.id)?;
        let item = review::item(core, entry).await?;
        let files: Vec<&str> = item
            .files
            .iter()
            .take(MAX_FILES)
            .map(|f| f.path.as_str())
            .collect();
        let new = NewSession {
            project: entry.project.clone(),
            agent: part.agent,
            mode: SessionMode::Research,
            prompt: prompt(entry.summary.as_deref(), &files),
            context: Some(crate::context::Context {
                text: part.note.clone(),
                images: Vec::new(),
            }),
            cwd: Some(dir),
            tools: None,
            from: MessageFrom::Ovra,
            account: None,
            queued: false,
            preparing: false,
            no_web: true,
            level: part.level.unwrap_or_default(),
            pick: None,
            plan_first: false,
            schedule: None,
            review_of_worker: worker,
            access: None,
            title: Some(format!("Check of {name}")),
        };
        crate::agents::start(&core.agents_ctx(), new).await
    }
    .await;
    let state = core.orchestration_state();
    match started {
        Ok(info) => {
            state.lock().checkers.insert(
                entry.id.clone(),
                Running {
                    session: info.id,
                    part: entry.session.clone(),
                    template: part.template,
                },
            );
        }
        Err(e) => refused(core, entry, &name, &e.message),
    }
}

/// Not checked is not passed: the person decides, and the lead hears why.
fn refused(core: &Core, entry: &review::Entry, name: &str, why: &str) {
    core.orchestration_state()
        .lock()
        .checked
        .insert(entry.id.clone(), Found::Problems);
    let why = crate::provenance::escaped(why);
    tell_lead(
        core,
        &entry.session,
        &format!("The check before Keep of worker {name} could not start: {why}"),
    );
}

/// Starts the checks that wait for a research place, in the background.
fn start_waiting(core: &Core) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let waiting: Vec<review::Entry> = {
        let state = core.orchestration_state();
        let guard = state.lock();
        guard
            .reviews
            .iter()
            .filter(|r| {
                r.requested
                    && r.state == ReviewState::Open
                    && r.mode == SessionMode::Isolated
                    && !guard.checkers.contains_key(&r.id)
                    && !guard.checked.contains_key(&r.id)
            })
            .cloned()
            .collect()
    };
    if waiting.is_empty() {
        return;
    }
    let core = core.clone();
    runtime.spawn(async move {
        for entry in waiting {
            start(&core, &entry).await;
        }
    });
}

/// What the check found for `review`, once it ended; `None` while it runs
/// or when none was asked.
pub(super) fn found(state: &super::State, review: &ReviewId) -> Option<Found> {
    state.checked.get(review).copied()
}

/// Whether a check of `review` runs.
pub(super) fn running(state: &super::State, review: &ReviewId) -> bool {
    state.checkers.contains_key(review)
}

/// Follows `session`: a checker that ended its turn reports; a part that
/// works again is judged anew next time.
pub(super) fn on_status(core: &Core, session: &SessionId, status: &AgentStatus) {
    if *status == AgentStatus::Working {
        forget(core, session);
        return;
    }
    if !(*status == AgentStatus::Idle || status.is_ended()) {
        return;
    }
    // A research place may have freed.
    let research = core
        .sessions()
        .find(session, |s| s.info().mode == SessionMode::Research)
        .unwrap_or(false);
    if research {
        start_waiting(core);
    }
    let done = {
        let state = core.orchestration_state();
        let mut guard = state.lock();
        let id = guard
            .checkers
            .iter()
            .find(|(_, r)| &r.session == session)
            .map(|(id, _)| id.clone());
        id.and_then(|id| guard.checkers.remove(&id).map(|r| (id, r)))
    };
    let Some((id, run)) = done else { return };
    let words = results::turn_words(core, session).unwrap_or_default();
    let clean = matches!(status, AgentStatus::Idle) && says_nothing(&words);
    let found = if clean {
        Found::Nothing
    } else {
        Found::Problems
    };
    core.orchestration_state().lock().checked.insert(id, found);
    if !status.is_ended() {
        let _ = crate::agents::stop(&core.agents_ctx(), session.clone());
    }
    if !clean {
        let name = worker_name(core, &run.part).unwrap_or_default();
        let answer: String = words.chars().take(MAX_ANSWER).collect();
        let what = if answer.trim().is_empty() {
            "ended without an answer".to_owned()
        } else {
            format!(
                "found problems; check them before the part's work is kept:\n{}",
                crate::untrusted::untrusted("check before keep", &answer)
            )
        };
        tell_lead(
            core,
            &run.part,
            &format!(
                "The check before Keep of worker {name} by {} {what}",
                run.template
            ),
        );
    }
    auto_keep::consider(core, &run.part);
}

/// Drops what is known of `part`'s checks: it changes its files again.
fn forget(core: &Core, part: &SessionId) {
    let stale: Vec<SessionId> = {
        let state = core.orchestration_state();
        let mut guard = state.lock();
        let items: Vec<ReviewId> = guard
            .reviews
            .iter()
            .filter(|r| &r.session == part)
            .map(|r| r.id.clone())
            .collect();
        let mut stale = Vec::new();
        for id in items {
            guard.checked.remove(&id);
            if let Some(run) = guard.checkers.remove(&id) {
                stale.push(run.session);
            }
        }
        stale
    };
    for session in stale {
        let _ = crate::agents::stop(&core.agents_ctx(), session);
    }
}

fn says_nothing(words: &str) -> bool {
    let line = words.trim().trim_end_matches('.');
    line.eq_ignore_ascii_case(NONE)
}

fn worker_name(core: &Core, part: &SessionId) -> Option<String> {
    let state = core.orchestration_state();
    let guard = state.lock();
    guard
        .tasks
        .iter()
        .flat_map(|t| t.workers.iter())
        .find(|w| &w.session == part)
        .map(|w| w.name.clone())
}

fn tell_lead(core: &Core, part: &SessionId, text: &str) {
    let lead = {
        let state = core.orchestration_state();
        let guard = state.lock();
        guard
            .tasks
            .iter()
            .find(|t| !t.solo && t.workers.iter().any(|w| &w.session == part))
            .map(|t| t.coordinator.clone())
    };
    let Some(lead) = lead else { return };
    // A lead that is stopping or gone simply misses the note.
    let _ = crate::agents::send(
        &core.agents_ctx(),
        lead,
        vec![(format!("Ovra: {text}"), MessageFrom::Ovra)],
    );
}

/// What the checker is asked: problems only, in the second opinion's
/// shape, or that there are none.
fn prompt(summary: Option<&str>, files: &[&str]) -> String {
    let summary = summary
        .map(|s| {
            format!(
                "\n\nThe agent's own summary:\n{}",
                crate::untrusted::untrusted("agent summary", s)
            )
        })
        .unwrap_or_default();
    format!(
        "Check these changes before they are kept\n\nAnother agent made changes in the folder you \
         are in, as part of a task. Find real problems: a bug, a broken edge case, a test that \
         checks nothing, something missing, a security hole. Leave out style and taste. Only read \
         files: do not edit files or run commands.\n\nList at most 12 problems, most serious \
         first, one per line, exactly like this:\n- [high] path/to/file.ts:42 - what is wrong \
         and why it matters\nUse high, medium or low. If you find no real problem, answer only: \
         {NONE}.\n\nChanged files:\n{}{summary}",
        crate::untrusted::untrusted("changed files", &files.join("\n"))
    )
}
