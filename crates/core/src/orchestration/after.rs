//! A solo task that follows another one (`docs/specs/task-after-task.md`):
//! it starts now on a copy of that task's work (`on_top`), or waits for
//! that task's keep and then starts from the project (`after_keep`).

use std::path::Path;

use super::{Result, State, Workspace, conflict, review, slots, tasks};
use crate::Core;
use crate::agents;
use crate::protocol::agents::{AgentMessage, MessageFrom, SessionId};
use crate::protocol::levels::TaskLevels;
use crate::protocol::orchestration::{
    After, AfterStart, AfterState, OrchestrationEvent, Task, TaskId,
};
use crate::protocol::review::{ReviewRequest, ReviewState};
use crate::protocol::{ErrorCode, ProtocolError};

/// Ovra's words in the first message of an `on_top` task's agent.
const ON_TOP_NOTE: &str = "Ovra: this copy starts from the changes of an earlier task that \
                           waits for review; build on them.";

/// Where the task `entry` follows stands, from `state` as it is.
pub(super) fn standing(core: &Core, state: &State, entry: &tasks::Entry) -> Option<AfterState> {
    let after = entry.after.as_ref().filter(|_| !entry.after_done)?;
    let waiting = match after.start {
        AfterStart::OnTop => AfterState::KeepFirst,
        AfterStart::AfterKeep => AfterState::Waits,
    };
    let Some(first) = state.tasks.iter().find(|t| t.id == after.task) else {
        return Some(AfterState::Discarded);
    };
    let Some(worker) = first.workers.first() else {
        return Some(AfterState::Discarded);
    };
    let latest = state
        .reviews
        .iter()
        .rev()
        .find(|r| r.session == worker.session && r.project == first.project)
        .map(|r| r.state);
    match latest {
        Some(ReviewState::Approved | ReviewState::PartlyApproved) => None,
        Some(ReviewState::Rejected) => Some(AfterState::Discarded),
        Some(ReviewState::Open | ReviewState::Published) => Some(waiting),
        // Its session never got a copy: it went away without changes.
        None if first.ended => Some(AfterState::Discarded),
        None => {
            let ended = core
                .sessions()
                .find(&worker.session, |s| s.status().is_ended())
                .unwrap_or(true);
            Some(if ended {
                AfterState::Discarded
            } else {
                waiting
            })
        }
    }
}

/// Whether the queued `session` waits for the task its task follows.
pub(super) fn waits(core: &Core, state: &State, session: &SessionId) -> bool {
    state
        .tasks
        .iter()
        .find(|t| t.workers.iter().any(|w| &w.session == session))
        .filter(|t| {
            t.after
                .as_ref()
                .is_some_and(|a| a.start == AfterStart::AfterKeep)
        })
        .is_some_and(|t| standing(core, state, t).is_some())
}

/// Refuses a keep of `session`'s work while the task it builds on is not
/// kept: its changes would land without the ones they build on.
pub(super) fn may_keep(core: &Core, session: &SessionId) -> Result<()> {
    let state = core.orchestration_state();
    let guard = state.lock();
    let task = guard
        .tasks
        .iter()
        .find(|t| t.workers.iter().any(|w| &w.session == session));
    match task.and_then(|t| standing(core, &guard, t)) {
        Some(AfterState::KeepFirst) => Err(conflict(
            "this task builds on another task's changes: keep that task first",
        )),
        Some(AfterState::Discarded) => Err(conflict(
            "the task this one builds on was discarded: start it from the project or drop it",
        )),
        _ => Ok(()),
    }
}

/// A task of `project` was kept: tasks that waited for it start, within
/// the agent limit.
pub(super) fn kept(core: &Core, project: &crate::protocol::projects::ProjectId) {
    slots::start_queued(core, project);
}

/// Checks `after` for a new solo task of `project`; answers the snapshot
/// an `on_top` task starts from.
pub(super) async fn check(
    core: &Core,
    project: &crate::protocol::projects::ProjectId,
    after: &After,
) -> Result<Option<String>> {
    let first = tasks::find(core, &after.task)?;
    let follows = {
        let state = core.orchestration_state();
        let guard = state.lock();
        standing(core, &guard, &first).is_some()
    };
    if &first.project != project || !first.solo || first.attempt_of.is_some() || follows {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "a task follows one agent in its own copy, of this project, that is no attempt and \
             waits for no other task",
        ));
    }
    let Some(worker) = first.workers.first() else {
        return Err(conflict("the task it follows has not started yet"));
    };
    if after.start == AfterStart::AfterKeep {
        return Ok(None);
    }
    if tasks::cleaned(core, &worker.session) {
        return Err(conflict(
            "the copy of the task it follows was already removed",
        ));
    }
    let snapshot = core
        .worktrees()
        .snapshot(Path::new(&worker.worktree).to_owned())
        .await?;
    Ok(Some(snapshot))
}

/// The context of an `on_top` task's first message, with Ovra's note.
pub(super) fn with_note(context: Option<crate::context::Context>) -> crate::context::Context {
    match context {
        Some(mut c) => {
            c.text = format!("{ON_TOP_NOTE}\n\n{}", c.text);
            c
        }
        None => crate::context::Context {
            text: ON_TOP_NOTE.to_owned(),
            images: Vec::new(),
        },
    }
}

/// For an `after_keep` worker whose copy is about to be made: a snapshot
/// of the project as it is now, which its copy and review start from.
pub(super) async fn fresh_base(
    core: &Core,
    session: &SessionId,
    root: &Path,
    dir: &Path,
) -> Result<Option<String>> {
    let follows = tasks::of_worker(core, session).is_some_and(|t| {
        t.after
            .as_ref()
            .is_some_and(|a| a.start == AfterStart::AfterKeep)
    });
    if !follows {
        return Ok(None);
    }
    let worktrees = core.worktrees();
    let base = worktrees.snapshot(root.to_owned()).await?;
    let git = worktrees
        .git_files(root.to_owned())
        .await
        .ok()
        .map(|g| g.files);
    {
        let state = core.orchestration_state();
        let mut guard = state.lock();
        if let Some(task) = guard.tasks.iter_mut().find(|t| t.has_session(session)) {
            task.after_done = true;
        }
        state.save(&guard);
    }
    review::set_workspace(
        core,
        session,
        Workspace {
            dir: dir.to_owned(),
            base: base.clone(),
            git,
        },
    );
    Ok(Some(base))
}

/// `orchestration.unlink`.
pub(super) async fn unlink(core: &Core, task: &TaskId, drop: bool) -> Result<Task> {
    let entry = tasks::find(core, task)?;
    let Some(after) = entry.after.clone() else {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "this task follows no other task",
        ));
    };
    let standing = {
        let state = core.orchestration_state();
        let guard = state.lock();
        standing(core, &guard, &entry)
    };
    if standing.is_none() {
        return Err(conflict(
            "the task it follows was kept already; this task goes on as it is",
        ));
    }
    let Some(worker) = entry.workers.first().cloned() else {
        return Err(conflict("this task has not started yet"));
    };
    if drop || after.start == AfterStart::OnTop {
        let prompt = first_prompt(core, &worker.session);
        drop_task(core, &entry, &worker.session).await?;
        if drop {
            return tasks::find(core, task).map(|e| tasks::view(core, &e));
        }
        let (agent, access) = core.sessions().find(&worker.session, |s| {
            let info = s.info();
            (info.agent, info.access)
        })?;
        let prompt = prompt.ok_or_else(|| conflict("its first message could not be read"))?;
        let solo = tasks::Solo {
            agent,
            attempt_of: None,
            levels: TaskLevels::default(),
            plan_first: false,
            schedule: None,
            repos: Vec::new(),
            access,
            after: None,
        };
        return tasks::start_solo(core, entry.project.clone(), prompt, None, solo).await;
    }
    // A waiting task starts from the project now, as any queued worker.
    {
        let state = core.orchestration_state();
        let mut guard = state.lock();
        if let Some(t) = guard.tasks.iter_mut().find(|t| &t.id == task) {
            t.after_done = true;
        }
        state.save(&guard);
    }
    changed(core, &entry);
    slots::start_queued(core, &entry.project);
    tasks::find(core, task).map(|e| tasks::view(core, &e))
}

/// The person's first message to `session`.
fn first_prompt(core: &Core, session: &SessionId) -> Option<String> {
    let transcript = core.sessions().find(session, |s| s.transcript()).ok()?;
    transcript.into_iter().find_map(|m| match m {
        AgentMessage::UserText {
            text,
            from: MessageFrom::Person,
            ..
        } => Some(text),
        _ => None,
    })
}

/// Stops the task and discards what its copy changed; its link is done.
async fn drop_task(core: &Core, entry: &tasks::Entry, session: &SessionId) -> Result<()> {
    let open = {
        let state = core.orchestration_state();
        let mut guard = state.lock();
        let made = guard
            .tasks
            .iter()
            .flat_map(|t| &t.prep)
            .any(|p| &p.session == session && p.made);
        if let Some(t) = guard.tasks.iter_mut().find(|t| t.id == entry.id) {
            t.after_done = true;
        }
        state.save(&guard);
        guard
            .reviews
            .iter()
            .rev()
            .find(|r| &r.session == session && review::live(r.state))
            .filter(|_| made)
            .map(|r| r.id.clone())
    };
    let _ = agents::stop(&core.agents_ctx(), session.clone());
    if let Some(id) = open {
        // Nothing changed in its copy is fine: there is nothing to discard.
        let _ = review::handle(core, ReviewRequest::Reject { id }).await;
    }
    changed(core, entry);
    Ok(())
}

fn changed(core: &Core, entry: &tasks::Entry) {
    core.emit(OrchestrationEvent::Changed {
        project: entry.project.clone(),
        task: entry.id.clone(),
    });
}
