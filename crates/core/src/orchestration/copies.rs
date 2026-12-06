//! What a project's task copies take on disk, and the person's Clean up
//! (`docs/specs/worktree-setup.md`, "Disk use"): it ends the tasks whose
//! agents all stopped, so `tasks::clean_up` removes their copies once
//! nothing in them waits for the person.

use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::time::Instant;

use super::{Result, ready, review, tasks};
use crate::Core;
use crate::protocol::agents::{AgentStatus, SessionId};
use crate::protocol::orchestration::{Copies, DiskUsage};
use crate::protocol::projects::ProjectId;

/// Where `project`'s task copies go (`docs/specs/copies-in-project.md`):
/// its own `.ovra-copies` folder when it can have one, otherwise
/// `worktrees_dir/<project>` in Ovra's data folder. Called before the
/// snapshot a copy starts from, so that snapshot never holds other copies.
pub(super) async fn base(core: &Core, project: &ProjectId, worktrees_dir: &Path) -> PathBuf {
    if let Ok(root) = core.root(project)
        && let Ok(Some(dir)) = core.worktrees().copies_dir(root).await
    {
        return dir;
    }
    worktrees_dir.join(&project.0)
}

/// How long counting all of a project's copies may walk.
const BUDGET: Duration = Duration::from_secs(3);
/// How long counting the git history they share may walk.
const HISTORY_BUDGET: Duration = Duration::from_secs(1);

/// The project's tasks whose agents all stopped and that still have a copy,
/// by coordinator; then every copy still on disk.
fn find(core: &Core, project: &ProjectId) -> (Vec<SessionId>, Vec<PathBuf>) {
    let state = core.orchestration_state();
    let guard = state.lock();
    let mut stopped = Vec::new();
    let mut dirs = Vec::new();
    for task in guard.tasks.iter().filter(|t| &t.project == project) {
        let live: Vec<_> = task
            .workers
            .iter()
            .filter(|w| !task.cleaned.contains(&w.session))
            .collect();
        if live.is_empty() {
            continue;
        }
        for w in &live {
            dirs.push(PathBuf::from(&w.worktree));
            dirs.extend(w.repos.iter().map(|c| PathBuf::from(&c.worktree)));
        }
        // A session the core no longer knows runs no more.
        let all_ended = task.sessions().all(|s| {
            core.sessions()
                .find(s, |s| s.status().is_ended())
                .unwrap_or(true)
        });
        if all_ended {
            stopped.push(task.coordinator.clone());
        }
    }
    dirs.extend(ready::dir(&guard, project));
    (stopped, dirs)
}

/// What the project's copies take on disk, counted for at most [`BUDGET`].
pub(super) async fn view(core: &Core, project: &ProjectId) -> Result<Copies> {
    core.project_store().get(project)?;
    let (stopped, dirs) = find(core, project);
    let history = match dirs.is_empty() {
        true => None,
        false => history(core, project).await,
    };
    let disk = match core.orchestration_state().worktrees_dir {
        None => None,
        Some(_) => Some(count(core, dirs).await),
    };
    Ok(Copies {
        disk,
        stopped: u32::try_from(stopped.len()).unwrap_or(u32::MAX),
        history,
    })
}

/// The project's `.git/objects`: git keeps it once and every copy reads it
/// from there, so no copy's own size holds it. A project whose `.git` is a
/// file (a worktree or submodule itself) has no such folder and counts none.
async fn history(core: &Core, project: &ProjectId) -> Option<DiskUsage> {
    let objects = core.root(project).ok()?.join(".git").join("objects");
    let usage = core.worktrees().usage(objects, HISTORY_BUDGET).await.ok()?;
    (usage.bytes > 0).then_some(usage)
}

async fn count(core: &Core, dirs: Vec<PathBuf>) -> DiskUsage {
    let started = Instant::now();
    let mut total = DiskUsage {
        bytes: 0,
        complete: true,
        exact: true,
    };
    for dir in dirs {
        let left = BUDGET.saturating_sub(started.elapsed());
        if left.is_zero() {
            total.complete = false;
            break;
        }
        // A copy that went meanwhile counts as nothing.
        if let Ok(usage) = core.worktrees().usage(dir, left).await {
            total.bytes += usage.bytes;
            total.complete &= usage.complete;
            total.exact &= usage.exact;
        }
    }
    total
}

/// Ends the project's tasks whose agents all stopped, as the person's stop
/// of each would, and removes the copies nothing waits in. A copy whose
/// work still waits stays, without its build output: a build makes that
/// again, and it is never the work (an Xcode build of an app takes
/// gigabytes).
pub(super) async fn clean_up(core: &Core, project: &ProjectId) -> Result<Copies> {
    core.project_store().get(project)?;
    let (stopped, _) = find(core, project);
    for coordinator in &stopped {
        tasks::set_ended(core, coordinator, true);
    }
    tasks::clean_up(core, project).await;
    let (left, _) = find(core, project);
    for (session, dir, included) in built_in(core, &left) {
        if crate::servers::worktree_idle(core, &session).await {
            let _ = core.worktrees().drop_built(dir, included).await;
        }
    }
    view(core, project).await
}

/// The copies of the tasks led by `coordinators` (all their agents stopped)
/// that are still on disk, with what setup copied into each.
fn built_in(
    core: &Core,
    coordinators: &[SessionId],
) -> Vec<(SessionId, PathBuf, Vec<crate::services::IncludedFile>)> {
    let state = core.orchestration_state();
    let guard = state.lock();
    guard
        .tasks
        .iter()
        .filter(|t| coordinators.contains(&t.coordinator))
        .flat_map(|t| {
            t.workers
                .iter()
                .filter(|w| !t.cleaned.contains(&w.session))
                .map(|w| {
                    let included = t
                        .prep
                        .iter()
                        .find(|p| p.session == w.session)
                        .map(|p| p.included.clone())
                        .unwrap_or_default();
                    (w.session.clone(), PathBuf::from(&w.worktree), included)
                })
        })
        .collect()
}

/// Removes the build output in `session`'s copy once the person kept or
/// discarded its latest work and nothing runs in it: a build makes it
/// again if the task goes on, and the copy itself stays until its task
/// ends. Runs in the background, so a decision never waits for it.
pub(super) fn drop_built(core: &Core, session: &SessionId) {
    let found = {
        let state = core.orchestration_state();
        let guard = state.lock();
        let decided = guard
            .reviews
            .iter()
            .rev()
            .find(|r| &r.session == session)
            .is_some_and(review::all_decided);
        guard.tasks.iter().filter(|_| decided).find_map(|t| {
            let worker = t
                .workers
                .iter()
                .find(|w| &w.session == session && !t.cleaned.contains(session))?;
            let included = t
                .prep
                .iter()
                .find(|p| &p.session == session)
                .map(|p| p.included.clone())
                .unwrap_or_default();
            Some((PathBuf::from(&worker.worktree), included))
        })
    };
    let (Some((dir, included)), Ok(runtime)) = (found, tokio::runtime::Handle::try_current())
    else {
        return;
    };
    let (core, session) = (core.clone(), session.clone());
    runtime.spawn(async move {
        let busy = core
            .sessions()
            .find(&session, |s| {
                matches!(s.status(), AgentStatus::Starting | AgentStatus::Working)
            })
            .unwrap_or(false);
        if busy || !crate::servers::worktree_idle(&core, &session).await {
            return;
        }
        let _ = core.worktrees().drop_built(dir, included).await;
    });
}
