//! Ovra keeps a task's changes for the person (`docs/specs/auto-keep.md`):
//! with "Keep changes: Automatically", on by default, an item whose agent
//! asked for review is kept once its turn ended and the project's check
//! passed, as the person's own Keep would (no commit, so Undo works until
//! a commit takes the files in). Anything that needs a person's eyes stops
//! it, and the item waits as before: a failed or stale check, protected
//! files or git config, a file the project changed too, a weakened test or
//! check (an edited test that lost no assertion does not count), a
//! question to the person on the task's board, several attempts at one
//! prompt, a task across repositories, an item the person took in hand.

use super::{State, behind, board, check, review};
use crate::Core;
use crate::protocol::agents::{SessionId, SessionMode};
use crate::protocol::coordinator::Decides;
use crate::protocol::review::{ChangedBy, Held, ReviewId, ReviewState};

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
    let Some(entry) = review::of_session(core, session) else {
        return;
    };
    // How much the project's Coordinator decides (ADR 0028): Asks you
    // leaves every Keep to the person, On its own keeps what passes.
    let on = match super::coordinator::decides(core, &entry.project) {
        Decides::Asks => false,
        Decides::Alone => true,
        Decides::Balanced => core
            .project_store()
            .agent_settings()
            .is_ok_and(|s| !s.review_each),
    };
    if !on {
        return;
    }
    // A turn's end and its check's end may both ask: Keep itself lets one
    // through ([`review::keep`]).
    let id = entry.id.clone();
    let held = match keep_if_ready(core, &entry).await {
        Ok(held) => held,
        // What an earlier look found still stands.
        Err(e) => {
            tracing::debug!(review = %id.0, "not kept automatically: {}", e.message);
            return;
        }
    };
    // The bar names what held it, until a later look finds otherwise.
    if review::find(core, &id).is_ok_and(|now| now.state == ReviewState::Open && now.held != held) {
        let _ = review::update(core, &id, |e| e.held = held);
    }
}

/// Forgets every reason, once the person keeps changes themselves.
pub(super) fn forget(core: &Core) {
    let held: Vec<ReviewId> = {
        let state = core.orchestration_state();
        let guard = state.lock();
        guard
            .reviews
            .iter()
            .filter(|r| r.held.is_some())
            .map(|r| r.id.clone())
            .collect()
    };
    for id in held {
        let _ = review::update(core, &id, |e| e.held = None);
    }
}

/// Keeps `entry` if nothing in it needs the person; otherwise answers what
/// does, or `None` when it is not Ovra's to keep (yet).
async fn keep_if_ready(core: &Core, entry: &review::Entry) -> super::Result<Option<Held>> {
    let ready = {
        let state = core.orchestration_state();
        let guard = state.lock();
        waits_for_nobody(&guard, entry)
    };
    if !ready || review::busy(core, &entry.session) {
        return Ok(None);
    }
    // Read once: the fingerprint Keep checks names these very files.
    let (files, fingerprint, tree) = review::listed(core, entry, None).await?;
    if !files.iter().any(|f| f.by != ChangedBy::Outside) {
        return Ok(None);
    }
    if files.iter().any(|f| f.protected || f.blocked) {
        return Ok(Some(Held::Protected));
    }
    // The item marks a hooks folder inside the tree as protected too.
    let mut item = review::item(core, entry).await?;
    if !item.git_changes.is_empty() || item.git_unchecked {
        return Ok(Some(Held::Git));
    }
    if item.files.iter().any(|f| f.protected || f.blocked) {
        return Ok(Some(Held::Protected));
    }
    // The check before Keep, when the project sets one, found nothing
    // since the part last worked (ADR 0033). None yet (Ovra restarted):
    // it starts, and its end looks again.
    let checked = {
        let state = core.orchestration_state();
        let guard = state.lock();
        super::checker::found(&guard, &entry.id)
    };
    match checked {
        Some(super::checker::Found::Problems) => return Ok(Some(Held::Checker)),
        Some(super::checker::Found::Nothing) => {}
        None => {
            super::checker::start(core, entry).await;
            let state = core.orchestration_state();
            let guard = state.lock();
            if super::checker::running(&guard, &entry.id) {
                return Ok(None);
            }
            if super::checker::found(&guard, &entry.id) == Some(super::checker::Found::Problems) {
                return Ok(Some(Held::Checker));
            }
        }
    }
    // The project's check, when it has one, passed on these very files. A
    // run that went (the agent worked again, Ovra restarted) passed nothing.
    let root = core.root(&entry.project)?;
    match check::defined(core.fs_service(), &root).await {
        Ok(false) => {}
        Ok(true) => {
            // No run yet says nothing: its end looks again.
            match review::find(core, &entry.id)?.check {
                Some(c) if c.lets_keep(core, entry, tree.as_ref()).await => {}
                Some(_) => return Ok(Some(Held::Check)),
                None => return Ok(None),
            }
        }
        Err(_) => return Ok(None),
    }
    if let Ok(main) = core.worktrees().look(root.clone()).await {
        behind::fill(core, entry, &mut item, &root, &main).await;
    }
    if super::warnings::hold(&super::warnings::of(core, entry).await?) {
        return Ok(Some(Held::Tests));
    }
    let mut fingerprint = fingerprint;
    if let Some(behind) = item.behind.as_ref().filter(|b| !b.clashes.is_empty()) {
        // A file the project changed too: only a part whose Keep merges
        // goes on, once the project's changes merged in cleanly.
        let clash = Some(Held::Clash {
            files: behind.clashes.clone(),
        });
        if !behind.merges {
            return Ok(clash);
        }
        let merged = behind::merge_for_keep(core, &entry.id, fingerprint.clone(), false).await?;
        if merged == fingerprint {
            return Ok(clash);
        }
        fingerprint = merged;
    }
    let choice = review::Keep {
        commit: None,
        fingerprint,
        include_protected: false,
        auto: true,
        words: None,
    };
    review::keep(core, &entry.id, choice).await?;
    Ok(None)
}

/// What can be read from the state alone: an open worker item that asked
/// for review, of a task Ovra may keep for, with no check running and no
/// question to the person.
pub(super) fn waits_for_nobody(state: &State, entry: &review::Entry) -> bool {
    if entry.mode != SessionMode::Isolated
        || entry.state != ReviewState::Open
        || !entry.requested
        || entry.manual
        || running(state, &entry.session, &entry.id)
        || super::checker::running(state, &entry.id)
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
