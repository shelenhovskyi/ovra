//! A copy of the project made and set up ahead (`docs/specs/ready-copy.md`):
//! for a project whose copies run setup steps, Ovra keeps one copy with no
//! task, made from a snapshot and set up like a worker's. The next worker
//! that starts from the project as it is takes it, moved to the project's
//! files of that moment, and skips its own setup; then Ovra makes the next
//! one when there is room. A change to what the setup reads (its files, a
//! manifest or lock file) makes the copy useless: the task makes its own.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::time::Instant;

use super::{Result, State, prepare, setup, slots, tasks};
use crate::Core;
use crate::path::RelPath;
use crate::protocol::fs::EntryKind;
use crate::protocol::orchestration::{DiskUsage, ReadyCopy, ReadyState, TaskId};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{IncludedFile, SetupEnd, SetupSink};

/// A setup that takes longer than this is heavy...
const HEAVY_SETUP: Duration = Duration::from_secs(5 * 60);
/// ...and so is a copy larger than this: none is kept unless the person
/// turns it on.
const HEAVY_DISK: u64 = 2 << 30;
/// How long counting a ready copy's size may walk.
const USAGE_BUDGET: Duration = Duration::from_secs(2);

/// One project's copy made ahead and the person's choice about it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Ready {
    /// The person's "Keep a copy ready"; `None` follows `heavy`.
    choice: Option<bool>,
    /// A setup or copy of the project was heavy ([`HEAVY_SETUP`], [`HEAVY_DISK`]).
    heavy: bool,
    /// A task of the project made a copy of its own, or the person turned
    /// it on: one made ahead helps.
    wanted: bool,
    copy: Option<Ahead>,
    /// Copies made so far, for their names.
    made: u64,
    /// The fingerprint of the setup steps the person allowed in this
    /// project's copies (`prepare::gate`); `None` until they allowed any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    allowed: Option<String>,
    /// A copy is being made now.
    #[serde(skip)]
    making: bool,
}

impl Ready {
    fn on(&self) -> bool {
        self.choice.unwrap_or(!self.heavy)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Ahead {
    dir: PathBuf,
    branch: String,
    /// The snapshot it was made from.
    base: String,
    /// The first of its ports, which go with it to the task.
    port: u16,
    included: Vec<IncludedFile>,
    /// Its setup succeeded: a task may take it.
    ready: bool,
    disk: Option<DiskUsage>,
    /// A worker is taking it: its folder and ports stay out of reach
    /// until the worker holds them ([`settle`]).
    #[serde(default)]
    taken: Option<String>,
}

/// The first ports of the copies made ahead, taken like workers' blocks.
pub(super) fn ports(state: &State) -> impl Iterator<Item = u16> + '_ {
    state
        .ready
        .values()
        .filter_map(|r| r.copy.as_ref().map(|c| c.port))
}

/// The folder of `project`'s copy made ahead, which is no leftover.
pub(super) fn dir(state: &State, project: &ProjectId) -> Option<PathBuf> {
    let copy = state.ready.get(project)?.copy.as_ref()?;
    Some(copy.dir.clone())
}

/// The project and first port of the copy made ahead at `dir`.
pub(super) fn at(state: &State, dir: &Path) -> Option<(ProjectId, u16)> {
    state.ready.iter().find_map(|(project, ready)| {
        let copy = ready.copy.as_ref().filter(|c| c.dir == dir)?;
        Some((project.clone(), copy.port))
    })
}

/// Whether a change to `path` may make the setup give something else: its
/// own files, a file its steps name (`named`), the list of files copied
/// in, what git ignores, or a package manifest, lock or toolchain file.
fn shapes_setup(path: &str, named: &[String]) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    path.starts_with(".ovra/")
        || path.starts_with(".cargo/")
        || path == ".worktreeinclude"
        || named.iter().any(|n| n == path)
        || name == ".gitignore"
        || dependency_file(name)
}

/// Whether the file `name` says what a project depends on or builds
/// with: a package manifest, a lock or a toolchain file. One rule for the
/// setup's inputs and a pull request's risk (`docs/specs/pr-first.md`).
pub(super) fn dependency_file(name: &str) -> bool {
    matches!(
        name,
        "package.json"
            | "pnpm-workspace.yaml"
            | ".yarnrc.yml"
            | ".npmrc"
            | ".nvmrc"
            | ".node-version"
            | "bun.lockb"
            | "deno.json"
            | "Cargo.toml"
            | "go.mod"
            | "go.sum"
            | "go.work"
            | "pyproject.toml"
            | "setup.py"
            | "setup.cfg"
            | "Pipfile"
            | ".python-version"
            | "Gemfile"
            | "composer.json"
            | "pom.xml"
            | ".tool-versions"
            | "mise.toml"
            | ".mise.toml"
    ) || name.ends_with(".lock")
        || name.contains("-lock.")
        || name.starts_with("build.gradle")
        || name.starts_with("rust-toolchain")
        || (name.starts_with("requirements") && name.ends_with(".txt"))
}

/// The paths in the project that the steps at `dir` name, such as a
/// script they run (`./scripts/bootstrap.sh` names `scripts/bootstrap.sh`).
async fn named(core: &Core, dir: &Path) -> Vec<String> {
    let steps = prepare::read(core, dir).await.unwrap_or_default();
    setup::named_paths(&steps)
        .into_iter()
        .map(|p| p.as_str().to_owned())
        .collect()
}

/// The fingerprint of the setup steps the person allowed in `project`'s
/// copies, if any.
pub(super) fn allowed(core: &Core, project: &ProjectId) -> Option<String> {
    let state = core.orchestration_state();
    let guard = state.lock();
    guard.ready.get(project).and_then(|r| r.allowed.clone())
}

/// The person allowed the setup steps with `fingerprint` in `project`'s
/// copies: they run from now on, and steps that differ ask again.
pub(super) fn allow(core: &Core, project: &ProjectId, fingerprint: String) {
    let state = core.orchestration_state();
    let mut guard = state.lock();
    guard.ready.entry(project.clone()).or_default().allowed = Some(fingerprint);
    state.save(&guard);
}

/// A copy made ahead that a worker claimed.
pub(super) struct Taken {
    /// The worker's first port from now on: the copy's ports went with it.
    pub(super) port: u16,
    /// Its folder and what was copied in, unless it did not fit after all
    /// (removed by then): the worker then makes its own.
    pub(super) copy: Option<(PathBuf, Vec<IncludedFile>)>,
}

/// Hands `project`'s copy made ahead to the worker `name` of `task`, which
/// starts from the snapshot `base` on `branch`: the copy is moved to
/// `base` and its branch renamed. `None` when there is none. Either way the
/// project wants one from now on. The copy stays on record as taken until
/// the worker is registered ([`settle`]), so it is never a leftover.
pub(super) async fn take(
    core: &Core,
    task: &TaskId,
    name: &str,
    base: &str,
    branch: &str,
    reason: String,
) -> Option<Taken> {
    let state = core.orchestration_state();
    let (project, copy) = {
        let mut guard = state.lock();
        let project = guard.tasks.iter().find(|t| &t.id == task)?.project.clone();
        let ready = guard.ready.entry(project.clone()).or_default();
        ready.wanted = true;
        let on = ready.on();
        let copy = ready
            .copy
            .as_mut()
            .filter(|c| on && c.ready && c.taken.is_none())
            .map(|c| {
                c.taken = Some(taker(task, name));
                c.clone()
            });
        // Its ports go with it, taken by the worker under the same lock;
        // the worker's block until now is free again.
        if let Some(copy) = &copy
            && let Some(entry) = guard.tasks.iter_mut().find(|t| &t.id == task)
        {
            entry.set_port(name, copy.port);
        }
        state.save(&guard);
        (project, copy?)
    };
    let port = copy.port;
    let fits = match core.root(&project) {
        Ok(root) => fits(core, &root, &copy, base, branch).await.then_some(root),
        Err(_) => None,
    };
    let Some(root) = fits else {
        drop_taken(core, &project, task, name);
        if let Ok(root) = core.root(&project) {
            discard(core, &root, copy).await;
        }
        return Some(Taken { port, copy: None });
    };
    let _ = core.worktrees().lock(root, copy.dir.clone(), reason).await;
    Some(Taken {
        port,
        copy: Some((copy.dir, copy.included)),
    })
}

/// Whether nothing the setup reads changed from the copy's base to `base`;
/// then it is moved there on `branch`.
async fn fits(core: &Core, root: &Path, copy: &Ahead, base: &str, branch: &str) -> bool {
    let worktrees = core.worktrees();
    let named = named(core, &copy.dir).await;
    let changed = worktrees
        .diff(root.to_owned(), copy.base.clone(), base.to_owned())
        .await;
    let Ok(deltas) = changed else {
        return false;
    };
    let shapes = |p: &str| shapes_setup(p, &named);
    if deltas
        .iter()
        .any(|d| shapes(&d.path) || d.from.as_deref().is_some_and(shapes))
    {
        return false;
    }
    worktrees
        .reuse(
            root.to_owned(),
            copy.dir.clone(),
            copy.branch.clone(),
            branch.to_owned(),
            base.to_owned(),
        )
        .await
        .is_ok()
}

fn taker(task: &TaskId, name: &str) -> String {
    format!("{}/{name}", task.0)
}

/// Forgets the copy the worker `name` of `task` took.
fn drop_taken(core: &Core, project: &ProjectId, task: &TaskId, name: &str) {
    let state = core.orchestration_state();
    let mut guard = state.lock();
    settle(&mut guard, project, task, name);
    state.save(&guard);
}

/// Forgets `project`'s taken copy, under the lock that registers the
/// worker that took it (or drops it): from then on its folder is the
/// worker's, or gone. Saved by the caller.
pub(super) fn settle(state: &mut State, project: &ProjectId, task: &TaskId, name: &str) {
    let by = taker(task, name);
    if let Some(ready) = state.ready.get_mut(project) {
        ready.copy.take_if(|c| c.taken.as_ref() == Some(&by));
    }
}

/// Copies left half made or half taken when Ovra stopped go, unless a
/// worker holds the folder by now.
pub(super) fn restore(core: &Core, state: &mut State) {
    let held: Vec<PathBuf> = state
        .tasks
        .iter()
        .flat_map(|t| &t.workers)
        .map(|w| PathBuf::from(&w.worktree))
        .collect();
    let mut stale = Vec::new();
    for (project, ready) in &mut state.ready {
        if let Some(copy) = ready.copy.take_if(|c| !c.ready || c.taken.is_some())
            && !held.contains(&copy.dir)
        {
            stale.push((project.clone(), copy));
        }
    }
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    for (project, copy) in stale {
        let core = core.clone();
        runtime.spawn(async move {
            if let Ok(root) = core.root(&project) {
                discard(&core, &root, copy).await;
            }
        });
    }
}

/// The project was removed: its copy goes with its record.
pub(crate) fn forget_project(core: &Core, project: &ProjectId, root: &Path) {
    let copy = {
        let state = core.orchestration_state();
        let mut guard = state.lock();
        let copy = guard.ready.remove(project).and_then(|r| r.copy);
        state.save(&guard);
        copy
    };
    let (Some(copy), Ok(runtime)) = (copy, tokio::runtime::Handle::try_current()) else {
        return;
    };
    let (core, root) = (core.clone(), root.to_owned());
    runtime.spawn(async move { discard(&core, &root, copy).await });
}

/// Removes a copy made ahead with its branch. It holds no one's work; if
/// it cannot be removed it is left for the person, listed with the copies
/// no task uses.
async fn discard(core: &Core, root: &Path, copy: Ahead) {
    if tasks::remove(core, root, copy.dir, copy.included)
        .await
        .is_ok()
    {
        let _ = core
            .worktrees()
            .delete_branch(root.to_owned(), copy.branch, copy.base)
            .await;
    }
}

/// Makes `project`'s next copy ahead in the background if it wants one,
/// has none and fewer agents work than may.
pub(super) fn nudge(core: &Core, project: &ProjectId) {
    {
        let state = core.orchestration_state();
        let guard = state.lock();
        let Some(ready) = guard.ready.get(project) else {
            return;
        };
        if !ready.wanted || !ready.on() || ready.making || ready.copy.is_some() {
            return;
        }
    }
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let (core, project) = (core.clone(), project.clone());
    runtime.spawn(async move { make(&core, &project).await });
}

/// Claims the making of `project`'s copy; `false` when it is not wanted
/// now, already made or being made, or there is no room.
fn claim(core: &Core, project: &ProjectId, limit: usize) -> (bool, Option<Ahead>) {
    let state = core.orchestration_state();
    let mut guard = state.lock();
    let room = slots::count(core, &guard, project).0 < limit;
    let Some(ready) = guard.ready.get_mut(project) else {
        return (false, None);
    };
    if !ready.wanted || !ready.on() || ready.making || !room {
        return (false, None);
    }
    // One left half made goes first.
    let stale = ready.copy.take_if(|c| !c.ready && c.taken.is_none());
    if ready.copy.is_some() {
        return (false, stale);
    }
    ready.making = true;
    state.save(&guard);
    (true, stale)
}

/// Ends making `project`'s copy: `copy` is kept if set up and still
/// wanted, else removed.
async fn finish(core: &Core, project: &ProjectId, root: &Path, copy: Option<Ahead>) {
    let state = core.orchestration_state();
    let gone = {
        let mut guard = state.lock();
        // The project may have been removed meanwhile.
        let gone = match guard.ready.get_mut(project) {
            None => copy,
            Some(ready) => {
                ready.making = false;
                match copy {
                    Some(copy) if copy.ready && ready.on() => {
                        ready.copy = Some(copy);
                        None
                    }
                    other => {
                        ready.copy = None;
                        other
                    }
                }
            }
        };
        state.save(&guard);
        gone
    };
    if let Some(copy) = gone {
        discard(core, root, copy).await;
    }
}

async fn make(core: &Core, project: &ProjectId) {
    let (Some(worktrees_dir), Ok(root)) = (
        core.orchestration_state().worktrees_dir.clone(),
        core.root(project),
    ) else {
        return;
    };
    let limit = slots::limit(core);
    if crate::resources::holds_back(core) {
        return;
    }
    // Most projects have no setup steps: nothing to claim or save. Steps
    // the person has not allowed make no copy either: none would run.
    match prepare::gate(core, project, &root).await {
        prepare::Gate::Steps(steps) if !steps.is_empty() => {}
        _ => return,
    }
    let (claimed, stale) = claim(core, project, limit);
    if let Some(stale) = stale {
        discard(core, &root, stale).await;
    }
    if !claimed {
        return;
    }
    if prepare::low_disk(core, &worktrees_dir).await.is_some() {
        return finish(core, project, &root, None).await;
    }
    let copies = super::copies::base(core, project, &worktrees_dir).await;
    let Ok(base) = core.worktrees().snapshot(root.clone()).await else {
        return finish(core, project, &root, None).await;
    };
    let copy = {
        let state = core.orchestration_state();
        let mut guard = state.lock();
        let port = prepare::free_port(&guard);
        let ready = guard.ready.entry(project.clone()).or_default();
        let copy = port.map(|port| {
            ready.made += 1;
            let copy = Ahead {
                dir: copies.join("ready").join(ready.made.to_string()),
                branch: format!("ovra/ready/{}", ready.made),
                base,
                port,
                included: Vec::new(),
                ready: false,
                disk: None,
                taken: None,
            };
            // Its folder and ports are taken from now on.
            ready.copy = Some(copy.clone());
            copy
        });
        state.save(&guard);
        copy
    };
    let Some(copy) = copy else {
        return finish(core, project, &root, None).await;
    };
    let copy = set_up(core, project, &root, copy).await;
    finish(core, project, &root, copy).await;
}

/// Makes the copy's worktree and runs its setup as a worker's runs; the
/// copy with `ready` set, or `None` when a step failed (removed by then).
async fn set_up(core: &Core, project: &ProjectId, root: &Path, mut copy: Ahead) -> Option<Ahead> {
    let made = prepare::make(
        core,
        root,
        copy.dir.clone(),
        copy.branch.clone(),
        copy.base.clone(),
        "Ovra: copy made ahead".to_owned(),
    )
    .await;
    let Ok(made) = made else {
        return None;
    };
    copy.included = made.included;
    let started = Instant::now();
    // The copy's own steps, as a worker's would be: only as allowed.
    let done = match prepare::gate(core, project, &copy.dir).await {
        prepare::Gate::Steps(steps) if !steps.is_empty() => {
            let lines = steps.lines(&copy.dir, root, copy.port);
            let end = crate::servers::run_steps(
                core,
                project,
                None,
                copy.dir.clone(),
                lines,
                Arc::new(Quiet),
            )
            .await;
            matches!(end, Ok(SetupEnd::Done))
        }
        _ => false,
    };
    if !done {
        discard(core, root, copy).await;
        return None;
    }
    let took = started.elapsed();
    let disk = core
        .worktrees()
        .usage(copy.dir.clone(), USAGE_BUDGET)
        .await
        .ok();
    let heavy = took > HEAVY_SETUP || disk.is_some_and(|d| d.bytes > HEAVY_DISK);
    if heavy {
        let state = core.orchestration_state();
        let mut guard = state.lock();
        guard.ready.entry(project.clone()).or_default().heavy = true;
        state.save(&guard);
    }
    copy.ready = true;
    copy.disk = disk;
    Some(copy)
}

/// A copy made ahead shows no progress: no one waits for it.
#[derive(Debug)]
struct Quiet;

impl SetupSink for Quiet {
    fn step(&self, _: usize) {}
    fn output(&self, _: usize, _: Vec<String>) {}
}

/// `orchestration.ready`.
pub(super) async fn view(core: &Core, project: &ProjectId) -> Result<ReadyCopy> {
    let root = core.root(project)?;
    let read = prepare::read(core, &root).await;
    let needed = read.as_ref().is_ok_and(|steps| !steps.is_empty());
    // Only for a project without the file: a broken one is the person's.
    let suggested = match read {
        Ok(steps) if steps.is_empty() && !exists(core, &root, setup::FILE).await => {
            suggest(core, &root).await
        }
        _ => Vec::new(),
    };
    let guard = core.orchestration_state().lock();
    let ready = guard.ready.get(project).cloned().unwrap_or_default();
    let copy = ready.copy.as_ref();
    let state = match copy {
        Some(c) if c.taken.is_some() => ReadyState::None,
        Some(c) if c.ready => ReadyState::Ready,
        Some(_) => ReadyState::Making,
        None if ready.making => ReadyState::Making,
        None => ReadyState::None,
    };
    Ok(ReadyCopy {
        needed,
        on: ready.on(),
        state,
        disk: copy.and_then(|c| c.disk),
        suggested,
    })
}

/// Whether `path` exists in the project at `root`.
async fn exists(core: &Core, root: &Path, path: &str) -> bool {
    let Ok(path) = RelPath::parse(path) else {
        return false;
    };
    match core.fs_service().read_file(root.to_owned(), path).await {
        Ok(_) => true,
        Err(e) => e.code != ErrorCode::NotFound,
    }
}

/// The setup steps Ovra suggests from the lockfiles at the project's root
/// (`setup::suggest`).
async fn suggest(core: &Core, root: &Path) -> Vec<Vec<String>> {
    let Ok(listing) = core
        .fs_service()
        .list_dir(root.to_owned(), RelPath::root())
        .await
    else {
        return Vec::new();
    };
    let names: Vec<&str> = listing
        .entries
        .iter()
        .filter(|e| !e.ignored && e.kind == EntryKind::File)
        .map(|e| e.name.as_str())
        .collect();
    // Copies clone `node_modules` on a Mac's APFS; elsewhere usually not
    // (ext4, NTFS).
    setup::suggest(&names, cfg!(target_os = "macos"))
}

/// `orchestration.use_setup`: the person's Use on the suggested steps.
pub(super) async fn use_setup(core: &Core, project: &ProjectId) -> Result<ReadyCopy> {
    let root = core.root(project)?;
    let steps = suggest(core, &root).await;
    if steps.is_empty() {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "nothing to suggest for this project's copies",
        ));
    }
    // Fails when the file exists: the person's own steps stay.
    let path = RelPath::parse(setup::FILE)?;
    let text = setup::text(&steps);
    core.fs_service()
        .create_file(root.clone(), path, text.clone().into_bytes())
        .await?;
    // The person pressed Use on these very steps: the text written is
    // allowed, not whatever stands in the file by now.
    let written = setup::parse(&text).map_err(|e| ProtocolError::new(ErrorCode::Internal, e))?;
    if let Some(fingerprint) = prepare::setup_fingerprint(core, &root, &text, &written).await {
        allow(core, project, fingerprint);
    }
    view(core, project).await
}

/// `orchestration.set_ready`: on makes a copy when there is room, off
/// removes the one that is ready; one being made goes once it is.
pub(super) async fn set(core: &Core, project: &ProjectId, on: bool) -> Result<ReadyCopy> {
    let root = core.root(project)?;
    let gone = {
        let state = core.orchestration_state();
        let mut guard = state.lock();
        let ready = guard.ready.entry(project.clone()).or_default();
        ready.choice = Some(on);
        ready.wanted |= on;
        let gone = if on {
            None
        } else {
            ready.copy.take_if(|c| c.ready && c.taken.is_none())
        };
        state.save(&guard);
        gone
    };
    if let Some(copy) = gone {
        discard(core, &root, copy).await;
    }
    nudge(core, project);
    view(core, project).await
}

#[cfg(test)]
mod tests;
