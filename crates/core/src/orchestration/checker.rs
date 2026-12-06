//! Check before Keep (ADR 0033, `docs/specs/coordinator-setup.md`): when
//! a task's part asks for review and the project's "Checks before Keep"
//! step names a template, its agent reads the part's own copy as a second
//! opinion does (`docs/specs/second-opinion.md`: a research session,
//! read-only, no web). Keep waits for it, the person's and Ovra's; Ovra
//! keeps the changes by itself only once it found nothing in these very
//! files. Anything else goes to the task's lead and holds the item for the
//! person.

use super::{auto_keep, board, results, review};
use crate::Core;
use crate::agents::NewSession;
use crate::protocol::agents::{AgentStatus, MessageFrom, SessionId, SessionMode};
use crate::protocol::review::{ReviewId, ReviewState};
use crate::protocol::{ErrorCode, ProtocolError};

/// The longest answer the lead gets, in characters.
const MAX_ANSWER: usize = 4000;

/// The most changed files the checker is told of.
const MAX_FILES: usize = 100;

/// The answer that says it found nothing.
const NONE: &str = "No problems found";

/// A check that runs, or starts.
#[derive(Debug, Clone)]
pub(super) struct Running {
    /// The checker's session; `None` while it starts.
    session: Option<SessionId>,
    /// The part it reads.
    part: SessionId,
    template: String,
    /// The item's files as the check read them ([`review::listed`]).
    files: Option<String>,
}

/// How a check ended, on which files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Checked {
    found: Found,
    files: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Found {
    Nothing,
    /// Problems, or it could not run or finish: the person decides.
    Problems,
}

/// What the check before Keep says of an item's files now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Gate {
    /// The project sets none.
    NotSet,
    /// It found nothing in these very files.
    Passed,
    /// It runs, or waits for a research place.
    Waits,
    /// It found problems, or could not run.
    Held,
}

/// The gate for `entry`'s `files` ([`review::listed`]'s fingerprint),
/// starting a check when none judged these files and none runs.
pub(super) async fn gate(core: &Core, entry: &review::Entry, files: Option<&String>) -> Gate {
    {
        let state = core.orchestration_state();
        let mut guard = state.lock();
        if guard.checkers.contains_key(&entry.id) {
            return Gate::Waits;
        }
        match guard.checked.get(&entry.id) {
            Some(c) if c.files.as_ref() == files && files.is_some() => {
                return match c.found {
                    Found::Nothing => Gate::Passed,
                    Found::Problems => Gate::Held,
                };
            }
            // Judged other files: it looks again.
            Some(_) => {
                guard.checked.remove(&entry.id);
            }
            None => {}
        }
    }
    start(core, entry, files.cloned()).await
}

/// Starts the check of `entry` as it is now, when its agent asks for review.
pub(super) async fn begin(core: &Core, entry: &review::Entry) {
    if let Ok((_, files, _)) = review::listed(core, entry, None).await {
        gate(core, entry, files.as_ref()).await;
    }
}

async fn start(core: &Core, entry: &review::Entry, files: Option<String>) -> Gate {
    if entry.mode != SessionMode::Isolated || entry.state != ReviewState::Open {
        return Gate::NotSet;
    }
    let part = match crate::team::parts::for_check(core, &entry.project).await {
        Ok(None) => return Gate::NotSet,
        Ok(Some(part)) => part,
        Err(why) => return refused(core, entry, &why, files),
    };
    let (task, name) = {
        let state = core.orchestration_state();
        let mut guard = state.lock();
        let Some(task) = guard
            .tasks
            .iter()
            .find(|t| t.workers.iter().any(|w| w.session == entry.session))
        else {
            return Gate::NotSet;
        };
        let name = task
            .workers
            .iter()
            .find(|w| w.session == entry.session)
            .map(|w| w.name.clone())
            .unwrap_or_default();
        let task = task.id.clone();
        // One check per item: claimed before anything is awaited.
        if guard.checkers.contains_key(&entry.id) || guard.checked.contains_key(&entry.id) {
            return Gate::Waits;
        }
        guard.checkers.insert(
            entry.id.clone(),
            Running {
                session: None,
                part: entry.session.clone(),
                template: part.template.clone(),
                files: files.clone(),
            },
        );
        (task, name)
    };
    let unclaim = || {
        core.orchestration_state().lock().checkers.remove(&entry.id);
    };
    let room = super::slots::capacity(core, &entry.project);
    if room.research_limit == 0 {
        unclaim();
        return refused(
            core,
            entry,
            "research agents are turned off in Settings",
            files,
        );
    }
    if room.research_working >= room.research_limit {
        // It starts when a research place frees ([`start_waiting`]).
        unclaim();
        return Gate::Waits;
    }
    let started = launch(core, entry, &part, &name).await;
    let state = core.orchestration_state();
    match started {
        Ok(session) => {
            let mut guard = state.lock();
            match guard.checkers.get_mut(&entry.id) {
                Some(run) => {
                    run.session = Some(session);
                    drop(guard);
                    if let Some(why) = part.fell_back {
                        board::record(core, &task, why);
                    }
                }
                // The part worked again meanwhile: this check is stale.
                None => {
                    drop(guard);
                    let _ = crate::agents::stop(&core.agents_ctx(), session);
                }
            }
            Gate::Waits
        }
        // Another start took the last research place: it waits.
        Err(e) if e.code == ErrorCode::Conflict => {
            unclaim();
            Gate::Waits
        }
        Err(e) => {
            unclaim();
            refused(core, entry, &e.message, files)
        }
    }
}

async fn launch(
    core: &Core,
    entry: &review::Entry,
    part: &crate::team::parts::Part,
    name: &str,
) -> Result<SessionId, ProtocolError> {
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
    crate::agents::start(&core.agents_ctx(), new)
        .await
        .map(|info| info.id)
}

/// Not checked is not passed: the person decides, and the lead hears why.
fn refused(core: &Core, entry: &review::Entry, why: &str, files: Option<String>) -> Gate {
    core.orchestration_state().lock().checked.insert(
        entry.id.clone(),
        Checked {
            found: Found::Problems,
            files,
        },
    );
    let name = worker_name(core, &entry.session).unwrap_or_default();
    let why = crate::provenance::escaped(why);
    tell_lead(
        core,
        &entry.session,
        &format!("The check before Keep of worker {name} could not run: {why}"),
    );
    Gate::Held
}

/// Looks again at the items that wait, in the background: a research
/// place may have freed.
pub(super) fn start_waiting(core: &Core) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let waiting: Vec<SessionId> = {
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
            .map(|r| r.session.clone())
            .collect()
    };
    let core = core.clone();
    runtime.spawn(async move {
        for session in waiting {
            if let Some(entry) = review::of_session(&core, &session) {
                begin(&core, &entry).await;
            }
        }
    });
}

/// Whether a check of `review` runs: Keep waits for it.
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
    let done = {
        let state = core.orchestration_state();
        let mut guard = state.lock();
        let id = guard
            .checkers
            .iter()
            .find(|(_, r)| r.session.as_ref() == Some(session))
            .map(|(id, _)| id.clone());
        id.and_then(|id| guard.checkers.remove(&id).map(|r| (id, r)))
    };
    let research = core
        .sessions()
        .find(session, |s| s.info().mode == SessionMode::Research)
        .unwrap_or(false);
    if let Some((id, run)) = done {
        finish(core, session, status, id, run);
    }
    if research {
        start_waiting(core);
    }
}

fn finish(core: &Core, session: &SessionId, status: &AgentStatus, id: ReviewId, run: Running) {
    let words = results::turn_words(core, session).unwrap_or_default();
    let clean = *status == AgentStatus::Idle && says_nothing(&words);
    let found = if clean {
        Found::Nothing
    } else {
        Found::Problems
    };
    let open = review::find(core, &id).is_ok_and(|e| e.state == ReviewState::Open);
    if open {
        core.orchestration_state().lock().checked.insert(
            id,
            Checked {
                found,
                files: run.files,
            },
        );
    }
    if !status.is_ended() {
        let _ = crate::agents::stop(&core.agents_ctx(), session.clone());
    }
    // Decided meanwhile: nothing is left to tell.
    if !open {
        return;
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
                stale.extend(run.session);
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
