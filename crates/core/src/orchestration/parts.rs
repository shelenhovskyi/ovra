//! The contract between a lead and its parts (ADR 0042 decision 8, from
//! Orca; `docs/specs/task-graph.md`, "Contracts for parts").
//!
//! - A part's request for review describes its copy as the request found
//!   it: a later dispatch (the lead's or the person's message) that changes
//!   the copy and ends without a request of its own voids it, so neither
//!   the lead's `settle_review` nor Ovra's Keep takes half-done rework. A
//!   turn that leaves the copy as it found it voids nothing.
//! - A part that ends with changes, no request and no open question of its
//!   own gets one finish note from Ovra; its lead is not woken for it (a
//!   lead sleeps until mail).
//! - Three failed attempts in a row (an end without the report, or a
//!   failure Ovra does not retry) stop the part: no more finish notes, and
//!   its lead's `send_message` no longer reaches it. The lead hears it
//!   once. Only the person's own message to the part clears the count
//!   (`settle::person_wrote`); the part's own request for review ends a
//!   run of failures too, its lead's on its behalf does not.
//!
//! Parts in Claude's cloud keep their own contract (an `Ovra-Part:` commit)
//! and none of this applies to them.

use super::review::{self, live};
use super::tasks;
use crate::Core;
use crate::protocol::agents::{MessageFrom, SessionId, SessionMode};
use crate::protocol::review::{ReviewId, ReviewState};
use crate::services::ToolRole;

/// Failed attempts that stop a part.
const MAX_FAILURES: u32 = 3;

/// The note a part gets when it ended with changes and no report.
pub(super) const FINISH: &str = "Ovra: your turn ended with changes in your copy and no \
     request_review, so they cannot be kept. Finish your subtask, then call request_review with \
     Done:, Checked: and Left:. If you cannot finish, call it anyway with Left: saying what \
     blocks you.";

/// The copy of `session`'s live isolated item, if it has one.
fn copy_of(core: &Core, session: &SessionId) -> Option<(review::Entry, std::path::PathBuf)> {
    review::of_session(core, session)
        .filter(|e| e.mode == SessionMode::Isolated && live(e.state))
        .map(|e| {
            let dir = e.workspace.dir.clone();
            (e, dir)
        })
}

/// Whether `session` is a part this contract binds: a part of a led task
/// that runs on this computer.
fn bound(core: &Core, session: &SessionId) -> bool {
    tasks::is_part(core, session) && !tasks::in_the_cloud(core, session)
}

/// A part's turn started: numbers it, then reads its copy's tree as the
/// turn found it, so its end can tell whether the turn changed
/// the copy. Soon: an agent needs a model's answer before its first tool
/// runs (as `super::step` assumes).
pub(super) fn turn_started(core: &Core, session: &SessionId) {
    if !bound(core, session) {
        return;
    }
    // Numbered first, so no earlier turn's start is left for this one.
    let turn = {
        let state = core.orchestration_state();
        let mut state = state.lock();
        state.turns_started += 1;
        let turn = state.turns_started;
        state.turn_trees.insert(session.clone(), (turn, None));
        turn
    };
    let Some((_, dir)) = copy_of(core, session) else {
        return;
    };
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let core = core.clone();
    let session = session.clone();
    runtime.spawn(async move {
        let Ok(tree) = core.worktrees().look(dir).await else {
            return;
        };
        // Only for the turn it was read for, if no newer one started.
        if let Some((now, found)) = core
            .orchestration_state()
            .lock()
            .turn_trees
            .get_mut(&session)
            && *now == turn
        {
            *found = Some(tree);
        }
    });
}

/// `caller` asked for review of the part `worker`: its copy as it is now
/// is what the request describes. The part's own request ends its run of failures; its lead's on its
/// behalf does not (only the person goes on with a part Ovra stopped).
pub(super) async fn requested(core: &Core, caller: ToolRole, worker: &SessionId) {
    if caller == ToolRole::Worker {
        core.orchestration_state().lock().failures.remove(worker);
    }
    let Some((entry, dir)) = copy_of(core, worker) else {
        return;
    };
    if let Ok(tree) = core.worktrees().look(dir).await {
        // Only onto the request it was read for, if it still stands.
        let _ = review::update_unseen(core, &entry.id, |e| {
            if e.requested && e.requests == entry.requests {
                e.requested_tree = Some(tree);
            }
        });
    }
}

/// `session` ended: its turns are forgotten. (A relaunch at a new access
/// level waits for its turn to end, `agents::relaunch`, so it cuts no
/// turn off.)
pub(super) fn session_ended(core: &Core, session: &SessionId) {
    let state = core.orchestration_state();
    let mut state = state.lock();
    state.turn_trees.remove(session);
    state.finishing.remove(session);
}

/// Whether `worker`'s turn end is still being read: what Ovra and the lead
/// would keep may yet lose its request ([`ended_without_report`]).
pub(super) fn ending(core: &Core, worker: &SessionId) -> bool {
    core.orchestration_state()
        .lock()
        .ending
        .get(worker)
        .is_some_and(|n| *n > 0)
}

/// Whether `worker` failed [`MAX_FAILURES`] times in a row.
pub(super) fn stopped_by_failures(core: &Core, worker: &SessionId) -> bool {
    core.orchestration_state()
        .lock()
        .failures
        .get(worker)
        .is_some_and(|n| *n >= MAX_FAILURES)
}

/// Whether the failure `line` of `session` is a failed attempt of a part:
/// not one Ovra tries again by itself (a passing error, a plan without
/// Fable going on on Opus), nor one only the person can fix (sign in,
/// limits, billing, access).
pub(super) fn own_failure(core: &Core, session: &SessionId, line: &str) -> bool {
    use crate::agents::{no_fable, plan_wait};
    !plan_wait::passing_failure(line)
        && !plan_wait::needs_person(line)
        && !no_fable::refused(line)
        && bound(core, session)
}

/// One more failed attempt of `worker`; `true` when it is the one that
/// stops the part.
pub(super) fn failed(core: &Core, worker: &SessionId) -> bool {
    let state = core.orchestration_state();
    let mut guard = state.lock();
    let n = guard.failures.entry(worker.clone()).or_default();
    *n += 1;
    *n == MAX_FAILURES
}

/// What its lead hears when `worker` failed for the last time.
pub(super) fn stop_line() -> String {
    format!(
        "failed {MAX_FAILURES} times in a row, so Ovra stops it here and will not resume it. Plan \
         another way (another worker with a new brief, or request_review its work if it is usable) \
         or ask the person"
    )
}

/// The item request `(item, count)` of a part at one moment.
type Asked = Option<(ReviewId, u64)>;

fn asked_now(core: &Core, worker: &SessionId) -> Asked {
    review::of_session(core, worker).map(|e| (e.id, e.requests))
}

/// The part `worker` of a led task ended a turn with no request for review
/// in it and no open question of its own. `dispatch`: the turn was started
/// by its lead's or the person's message, or by Ovra's finish note. Marks
/// the end as being read at once, so neither Ovra's Keep nor the lead's
/// settles it meanwhile, notes where the turn found the copy and which
/// request stood as it ended, then reads it in the background, after any
/// earlier end of the same part.
pub(super) fn ended_without_report(core: &Core, worker: &SessionId, dispatch: bool) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let asked = asked_now(core, worker);
    let (started, reads) = {
        let state = core.orchestration_state();
        let mut state = state.lock();
        *state.ending.entry(worker.clone()).or_default() += 1;
        let started = state
            .turn_trees
            .get(worker)
            .and_then(|(_, tree)| tree.clone());
        let reads = state.reads.entry(worker.clone()).or_default().clone();
        (started, reads)
    };
    let core = core.clone();
    let worker = worker.clone();
    runtime.spawn(async move {
        let what = {
            let _one_at_a_time = reads.lock().await;
            read_end(&core, &worker, dispatch, started, asked).await
        };
        {
            let state = core.orchestration_state();
            let mut state = state.lock();
            if let Some(n) = state.ending.get_mut(&worker) {
                *n = n.saturating_sub(1);
                if *n == 0 {
                    // No read holds or waits for the lock: it can go.
                    state.ending.remove(&worker);
                    state.reads.remove(&worker);
                }
            }
        }
        if let Some(what) = what {
            tasks::tell_coordinator(&core, &worker, &what);
        }
        // Ovra's Keep looks again now that the end is read.
        super::auto_keep::consider(&core, &worker);
    });
}

/// [`ended_without_report`]'s reading of a turn that found the copy at
/// `started` and ended with `asked` standing: what the lead hears, if
/// anything.
async fn read_end(
    core: &Core,
    worker: &SessionId,
    dispatch: bool,
    started: Option<String>,
    asked: Asked,
) -> Option<String> {
    let Some((entry, dir)) = copy_of(core, worker) else {
        return Some(READ_ONLY.to_owned());
    };
    // A request made since the turn ended (the part's while idle, or its
    // lead's for it) is the part's report.
    if asked_now(core, worker) != asked {
        return None;
    }
    // Its own copy: Ovra cannot tell who wrote a file there, so every
    // change counts (`review::item` marks them all the agent's).
    let changed = review::item(core, &entry)
        .await
        .is_ok_and(|i| !i.files.is_empty() || !i.git_changes.is_empty());
    if !changed {
        return Some(READ_ONLY.to_owned());
    }
    let now = core.worktrees().look(dir).await.ok();
    // A request stands while the copy is the one it described, or when
    // this turn left the copy as it found it (what changed it meanwhile,
    // such as the project's changes brought in, is not the turn's).
    let left_alone = started.is_some() && started == now;
    let stands = entry.state == ReviewState::Open
        && entry.requested
        && match (&entry.requested_tree, &now) {
            (Some(asked), Some(now)) => asked == now || left_alone,
            // Asked before Ovra kept trees.
            (None, Some(_)) => !dispatch || left_alone,
            (_, None) => true,
        };
    if stands {
        return Some("ended its turn; its request for review stands".to_owned());
    }
    // Voids only the request that stood as the turn ended; one made since
    // is the part's report.
    let mut asked_since = false;
    let _ = review::update(core, &entry.id, |e| {
        asked_since = Some((e.id.clone(), e.requests)) != asked;
        if e.requested && !asked_since {
            e.requested = false;
            e.requested_tree = None;
        }
    });
    if asked_since {
        return None;
    }
    if failed(core, worker) {
        return Some(stop_line());
    }
    if stopped_by_failures(core, worker) {
        return None;
    }
    let parts = vec![(FINISH.to_owned(), MessageFrom::Ovra)];
    core.orchestration_state()
        .lock()
        .finishing
        .insert(worker.clone());
    if review::continue_session(core, worker, parts).await.is_err() {
        core.orchestration_state().lock().finishing.remove(worker);
        return Some("ended its turn with changes and without asking for review".to_owned());
    }
    None
}

/// What a lead hears of a part that ended changing no files: its last
/// message is its report.
const READ_ONLY: &str = "ended its turn without changes; its last message is its report";

/// Whether Ovra's finish note started `worker`'s turn that just ended;
/// forgets it.
pub(super) fn take_finishing(core: &Core, worker: &SessionId) -> bool {
    core.orchestration_state().lock().finishing.remove(worker)
}
