//! Work that Ovra's quit or crash cut off goes on by itself once the core
//! starts again (`docs/specs/stuck-and-resume.md`, "Going on by itself"):
//! a task's lead first, then its parts, each with its own conversation,
//! copy, account and access level (`agents::resume`). The agent cap holds:
//! a part with no free place waits for one, like a queued part. Only what
//! the last run left in the middle of its work goes on: a session an
//! earlier run cut off, or a task the person stopped, stays as it is.

use super::{lead, review, slots, tasks};
use crate::Core;
use crate::agents;
use crate::protocol::agents::{MessageFrom, SessionId, SessionMode};
use crate::protocol::projects::ProjectId;
use crate::services::ToolRole;

/// Continues each session the core's load found cut off: coordinators
/// first, so that their parts have someone to report to. One without a
/// free place waits for one ([`go_on_waiting`]); one that cannot go on for
/// another reason stays cut off, and the person's Continue says why.
pub(crate) async fn go_on(core: &Core) {
    super::coordinator::send_again(core);
    // No turn that began a merge outlives a quit: its marked files go back.
    let merging: Vec<SessionId> = {
        let state = core.orchestration_state();
        let guard = state.lock();
        guard
            .reviews
            .iter()
            .filter(|e| e.merging.is_some())
            .map(|e| e.session.clone())
            .collect()
    };
    for session in &merging {
        super::merge::turn_over(core, session);
    }
    let mut cut: Vec<(SessionId, bool)> = core
        .sessions()
        .take_cut_at_load()
        .into_iter()
        .filter(|id| !stopped_task(core, id))
        .map(|id| {
            let coordinator = core
                .sessions()
                .find(&id, |s| {
                    s.launch().and_then(|l| l.tools) == Some(ToolRole::Coordinator)
                })
                .unwrap_or(false);
            (id, coordinator)
        })
        .collect();
    cut.sort_by_key(|(_, coordinator)| !coordinator);
    for (session, _) in cut {
        if !try_one(core, &session).await {
            let state = core.orchestration_state();
            state.lock().go_on.push(session);
        }
    }
    // What goes on is known now: the copies nothing waits in go.
    tasks::tidy_from_now_on(core).await;
}

/// A place may have freed in `project`: the oldest session that waits for
/// one goes on, then the next, while places last.
pub(super) fn go_on_waiting(core: &Core, project: &ProjectId) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let state = core.orchestration_state();
    let waiting = state.lock().go_on.clone();
    // Read without the orchestration lock, which is never held around the
    // sessions' own.
    let Some(session) = waiting.into_iter().find(|id| {
        core.sessions()
            .find(id, |s| &s.info().project == project)
            .unwrap_or(false)
    }) else {
        return;
    };
    let next = {
        let mut guard = state.lock();
        let at = guard.go_on.iter().position(|id| id == &session);
        at.map(|at| guard.go_on.remove(at))
    };
    let Some(session) = next else {
        return;
    };
    let (core, project) = (core.clone(), project.clone());
    runtime.spawn(async move {
        if try_one(&core, &session).await {
            go_on_waiting(&core, &project);
        } else {
            // Still no place: it stays first in line.
            let state = core.orchestration_state();
            state.lock().go_on.insert(0, session);
        }
    });
}

/// Continues `session` if it is still cut off; `false` only while it waits
/// for a free place.
async fn try_one(core: &Core, session: &SessionId) -> bool {
    let Ok(info) = core.sessions().find(session, |s| s.info()) else {
        return true;
    };
    // The person went on with it, or stopped its task, meanwhile.
    if !info.interrupted || !info.status.is_ended() || stopped_task(core, session) {
        return true;
    }
    let note = vec![(agents::INTERRUPTED_NOTE.to_owned(), MessageFrom::Ovra)];
    // Its turn's end tells its lead, as a lead's own message would; marked
    // first, as the turn may end before the resume returns.
    let part = tasks::of_worker(core, session).is_some();
    if part {
        lead::went_on_after_restart(core, session);
    }
    let went = review::continue_session(core, session, note).await.is_ok();
    if !went && part {
        lead::take_went_on(core, session);
    }
    went || !full(core, &info.project, info.mode)
}

/// Whether `project` has no place free for a session of `mode`.
fn full(core: &Core, project: &ProjectId, mode: SessionMode) -> bool {
    !slots::has_room(core, project, mode)
}

/// Whether `session` belongs to a task someone stopped.
fn stopped_task(core: &Core, session: &SessionId) -> bool {
    core.orchestration_state()
        .lock()
        .tasks
        .iter()
        .any(|t| t.ended && t.sessions().any(|s| s == session))
}
