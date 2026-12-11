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
use crate::protocol::orchestration::{Copies, DiskUsage, KeptCopy, KeptWhy};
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
        kept: Vec::new(),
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
    let mut copies = view(core, project).await?;
    copies.kept = kept(core, project, crate::agents::now_ms()).await;
    Ok(copies)
}

/// Each of `project`'s tasks that still has a copy, with why it stays, by
/// the same rules removal follows (`tasks::clean_up_at`): a task not over
/// works; an over one keeps a copy for its first worker that git refused
/// to remove, whose work is not settled (`review::settled_why`), in which
/// a server runs, or whose linked copies hold work. Before Clean up only
/// a count was shown, with a guessed reason ("until you keep or discard")
/// that was wrong for a server, a git refusal or an Undo (item G5 of the
/// 2026-12-11 comparison with Orca).
pub(super) async fn kept(core: &Core, project: &ProjectId, now: u64) -> Vec<KeptCopy> {
    let tasks: Vec<(KeptCopy, Vec<crate::protocol::orchestration::Worker>)> = {
        let state = core.orchestration_state();
        let guard = state.lock();
        guard
            .tasks
            .iter()
            .filter(|t| &t.project == project)
            .filter_map(|t| {
                let live: Vec<_> = t
                    .workers
                    .iter()
                    .filter(|w| !t.cleaned.contains(&w.session))
                    .cloned()
                    .collect();
                let working = !tasks::over(core, &guard.go_on, t, now);
                let copy = KeptCopy {
                    task: t.id.clone(),
                    coordinator: t.coordinator.clone(),
                    why: KeptWhy::Working,
                };
                (!live.is_empty()).then(|| (copy, if working { Vec::new() } else { live }))
            })
            .collect()
    };
    let mut kept = Vec::new();
    for (mut copy, workers) in tasks {
        if workers.is_empty() {
            kept.push(copy);
            continue;
        }
        for worker in &workers {
            let why = match (
                &worker.kept,
                review::settled_why(core, &worker.session, project).await,
            ) {
                (Some(reason), _) => Some(KeptWhy::Git {
                    reason: reason.clone(),
                }),
                (None, Err(why)) => Some(why),
                (None, Ok(_)) if !crate::servers::worktree_idle(core, &worker.session).await => {
                    Some(KeptWhy::Server)
                }
                (None, Ok(_)) => super::repos::settled(core, worker)
                    .await
                    .is_none()
                    .then_some(KeptWhy::Linked),
            };
            if let Some(why) = why {
                copy.why = why;
                kept.push(copy);
                break;
            }
        }
    }
    kept
}

/// Lets `project`'s task copies go before the project itself is removed
/// from the list: with it go its sessions and, at the next start, its
/// tasks, so a copy left then has no record and nothing would ever remove
/// it or show it. The person removing the project ends its tasks and the
/// Undo of its discards; every settled copy goes now. Refused, with
/// nothing of the project removed, while one of its agents still runs or
/// a copy holds work nobody kept or discarded.
pub(crate) async fn before_project_removed(core: &Core, project: &ProjectId) -> Result<()> {
    let leads: Vec<(String, SessionId, bool)> = {
        let state = core.orchestration_state();
        let guard = state.lock();
        guard
            .tasks
            .iter()
            .filter(|t| &t.project == project)
            .filter(|t| t.workers.iter().any(|w| !t.cleaned.contains(&w.session)))
            .map(|t| {
                let runs = t.sessions().any(|s| {
                    core.sessions()
                        .find(s, |s| !s.status().is_ended())
                        .unwrap_or(false)
                });
                (t.id.0.clone(), t.coordinator.clone(), runs)
            })
            .collect()
    };
    if let Some((task, ..)) = leads.iter().find(|(.., runs)| *runs) {
        return Err(super::conflict(format!(
            "task {task} of this project still runs: stop it first"
        )));
    }
    for (_, coordinator, _) in &leads {
        tasks::set_ended(core, coordinator, true);
    }
    review::end_discard_undo(core, project);
    tasks::clean_up(core, project).await;
    let left = {
        let state = core.orchestration_state();
        let guard = state.lock();
        guard
            .tasks
            .iter()
            .filter(|t| &t.project == project)
            .find(|t| t.workers.iter().any(|w| !t.cleaned.contains(&w.session)))
            .map(|t| t.id.0.clone())
    };
    match left {
        Some(task) => Err(super::conflict(format!(
            "task {task} of this project holds changes nobody kept or discarded: decide them \
             in Reviews first"
        ))),
        None => Ok(()),
    }
}

/// The base of `worker`'s copy if every change in it is already in the
/// project's folder at `root`, file for file with the same content, so
/// removing the copy loses nothing: `None` when any differs, when the copy
/// has parts in other repositories, or when either cannot be read.
pub(super) async fn in_project(
    core: &Core,
    root: &Path,
    worker: &crate::protocol::orchestration::Worker,
) -> Option<String> {
    in_project_at(core, root, worker)
        .await
        .map(|(base, _)| base)
}

/// [`in_project`], with the look of the copy it compared, so what acts on
/// the answer reads that very look.
pub(super) async fn in_project_at(
    core: &Core,
    root: &Path,
    worker: &crate::protocol::orchestration::Worker,
) -> Option<(String, String)> {
    if !worker.repos.is_empty() {
        return None;
    }
    // Only work nobody decided on: a keep or replace that can be undone,
    // a partly approved item, a push or a discard keeps its copy as the
    // person's Clean up says.
    let project = core
        .sessions()
        .find(&worker.session, |s| s.info().project.clone())
        .ok()?;
    let entry = review::undecided(core, &worker.session, &project)?;
    let (dir, base) = (entry.workspace.dir.clone(), entry.workspace.base.clone());
    let worktrees = core.worktrees();
    let copy = worktrees.look(dir.clone()).await.ok()?;
    let changed = worktrees.diff(dir, base.clone(), copy.clone()).await.ok()?;
    let project = worktrees.look(root.to_owned()).await.ok()?;
    let differs = worktrees
        .diff(root.to_owned(), copy.clone(), project)
        .await
        .ok()?;
    let names = |deltas: &[crate::services::Delta]| -> std::collections::BTreeSet<String> {
        deltas
            .iter()
            .flat_map(|d| std::iter::once(d.path.clone()).chain(d.from.clone()))
            .collect()
    };
    // A copy without a change may be one its part still goes on in.
    (!changed.is_empty() && names(&changed).is_disjoint(&names(&differs))).then_some((base, copy))
}

/// What `clean_up_copies` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopiesCleaned {
    /// Copies removed.
    pub removed: u32,
    /// Copies that stay: their task still works, or they hold work that is
    /// not in the project's folder.
    pub left: u32,
}

impl Core {
    /// `clean_up_copies`: the person's Clean up for the caller's project,
    /// for an agent (owner, 2026-12-08): ends the tasks whose agents all
    /// stopped and removes their copies that nothing waits in, and those
    /// whose every change is already in the project's folder, the stopped
    /// parts of the caller's own task among them. A copy with work found
    /// nowhere else stays, and so does every copy of another running task.
    pub async fn clean_up_copies(
        &self,
        caller: &crate::services::ToolCaller,
    ) -> Result<CopiesCleaned> {
        let project = &caller.project;
        self.project_store().get(project)?;
        // Below Auto the person cleans up: an agent there asks them.
        let level = crate::agents::decides_at(self, &caller.session);
        if !matches!(
            level,
            Some(
                crate::protocol::policy::AccessLevel::Auto
                    | crate::protocol::policy::AccessLevel::Bypass
            )
        ) {
            return Err(crate::protocol::ProtocolError::new(
                crate::protocol::ErrorCode::Forbidden,
                "copies are cleaned up by an agent only at Auto or Bypass",
            ));
        }
        let (stopped, before) = find(self, project);
        for coordinator in &stopped {
            tasks::set_ended(self, coordinator, true);
        }
        tasks::clean_up_as(self, project, Some(&caller.session)).await;
        let (_, after) = find(self, project);
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        Ok(CopiesCleaned {
            removed: count(before.len().saturating_sub(after.len())),
            left: count(after.len()),
        })
    }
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
