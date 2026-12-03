//! Ovra keeps a task's changes for the person (`docs/specs/auto-keep.md`):
//! with "Keep changes: Automatically", on by default, an item whose agent
//! asked for review is kept once its turn ended and the project's check
//! passed, as the person's own Keep would (no commit, so Undo works until
//! a commit takes the files in). Anything that needs a person's eyes stops
//! it, and the item waits as before: a failed or stale check, protected
//! files or git config, a file the project changed too, a weakened test, a
//! question to the person on the task's board, several attempts at one
//! prompt, a task across repositories, an item the person took in hand.

use super::{State, behind, board, check, review};
use crate::Core;
use crate::protocol::agents::{SessionId, SessionMode};
use crate::protocol::review::{ChangedBy, ReviewCheckState, ReviewId, ReviewState};

/// Looks whether `session`'s item can be kept now, in the background.
pub(super) fn consider(core: &Core, session: &SessionId) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let (core, session) = (core.clone(), session.clone());
    runtime.spawn(async move { run(&core, &session).await });
}

/// [`consider`] for every item that waits for review, once the person
/// turned the setting on.
pub(super) fn all(core: &Core) {
    let sessions: Vec<SessionId> = {
        let state = core.orchestration_state();
        let guard = state.lock();
        guard
            .reviews
            .iter()
            .filter(|r| r.requested && r.state == ReviewState::Open)
            .map(|r| r.session.clone())
            .collect()
    };
    for session in sessions {
        consider(core, &session);
    }
}

pub(super) async fn run(core: &Core, session: &SessionId) {
    let on = core
        .project_store()
        .agent_settings()
        .is_ok_and(|s| !s.review_each);
    if !on {
        return;
    }
    let Some(entry) = review::of_session(core, session) else {
        return;
    };
    // One keep of an item at a time: a turn's end and its check's end may
    // both ask.
    let id = entry.id.clone();
    if !core.orchestration_state().lock().keeping.insert(id.clone()) {
        return;
    }
    let outcome = keep_if_ready(core, &entry).await;
    core.orchestration_state().lock().keeping.remove(&id);
    if let Err(e) = outcome {
        tracing::debug!(review = %id.0, "not kept automatically: {}", e.message);
    }
}

/// Keeps `entry` if nothing in it needs the person; `Ok` when it waits.
async fn keep_if_ready(core: &Core, entry: &review::Entry) -> super::Result<()> {
    let ready = {
        let state = core.orchestration_state();
        let guard = state.lock();
        waits_for_nobody(&guard, entry)
    };
    if !ready || review::busy(core, &entry.session) {
        return Ok(());
    }
    // Read once: the fingerprint Keep checks names these very files.
    let (files, fingerprint, tree) = review::listed(core, entry, None).await?;
    if !files.iter().any(|f| f.by != ChangedBy::Outside)
        || files.iter().any(|f| f.protected || f.blocked)
    {
        return Ok(());
    }
    let mut item = review::item(core, entry).await?;
    if !item.git_changes.is_empty() || item.git_unchecked {
        return Ok(());
    }
    // The project's check, when it has one, judged these files and passed.
    if let Some(check) = check::view(core, entry, tree.as_ref())
        && (check.state != ReviewCheckState::Passed || check.stale)
    {
        return Ok(());
    }
    if let Ok(root) = core.root(&entry.project)
        && let Ok(main) = core.worktrees().look(root.clone()).await
    {
        behind::fill(core, entry, &mut item, &root, &main).await;
    }
    if !super::warnings::of(core, entry).await?.is_empty() {
        return Ok(());
    }
    let mut fingerprint = fingerprint;
    if let Some(behind) = item.behind.as_ref().filter(|b| !b.clashes.is_empty()) {
        // A file the project changed too: only a part whose Keep merges
        // goes on, once the project's changes merged in cleanly.
        if !behind.merges {
            return Ok(());
        }
        let merged = behind::merge_for_keep(core, &entry.id, fingerprint.clone(), false).await?;
        if merged == fingerprint {
            return Ok(());
        }
        fingerprint = merged;
    }
    let choice = review::Keep {
        commit: None,
        fingerprint,
        include_protected: false,
        auto: true,
    };
    review::keep(core, &entry.id, choice).await?;
    Ok(())
}

/// What can be read from the state alone: an open worker item that asked
/// for review, of a task Ovra may keep for, with no check running and no
/// question to the person.
fn waits_for_nobody(state: &State, entry: &review::Entry) -> bool {
    if entry.mode != SessionMode::Isolated
        || entry.state != ReviewState::Open
        || !entry.requested
        || entry.manual
        || running(state, &entry.session, &entry.id)
    {
        return false;
    }
    let Some(task) = state
        .tasks
        .iter()
        .find(|t| t.workers.iter().any(|w| w.session == entry.session))
    else {
        return false;
    };
    // Several attempts at one prompt: the person picks one.
    let attempts = task.attempt_of.is_some()
        || state
            .tasks
            .iter()
            .any(|t| t.attempt_of.as_ref() == Some(&task.id));
    // The person stopped the task: it waits for them.
    !attempts
        && !task.ended
        && !task
            .workers
            .iter()
            .any(|w| w.session == entry.session && !w.repos.is_empty())
        && board::open_question_in(state, &task.id).is_none()
}

/// The item's check has not finished: its end looks again.
fn running(state: &State, session: &SessionId, review: &ReviewId) -> bool {
    state
        .checks
        .get(session)
        .is_some_and(|run| run.unfinished_for(review))
}
