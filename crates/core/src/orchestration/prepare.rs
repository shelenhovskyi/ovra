//! A worker's new worktree made ready before its agent starts
//! (`docs/specs/worktree-setup.md`): locked, the files `.worktreeinclude`
//! lists copied in, the steps of `.ovra/worktree.json` run in its pod with
//! a block of ports of its own. Meanwhile the worker is `preparing` and
//! takes a place; a failed step keeps it from starting until the
//! coordinator or the person retries or starts it anyway.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::time::Instant;

use super::{Result, State, conflict, setup, slots, tasks};
use crate::Core;
use crate::agents::{self, AgentHost};
use crate::core::WeakCore;
use crate::path::RelPath;
use crate::protected::COPIES_DIR;
use crate::protocol::ErrorCode;
use crate::protocol::agents::{AgentStatus, MessageFrom, SessionId};
use crate::protocol::fs::{DirListing, EntryKind, FileBody};
use crate::protocol::orchestration::{Leftover, OrchestrationEvent, SetupAllow, SetupProgress};
use crate::protocol::projects::ProjectId;
use crate::services::{CommandLine, IncludedFile, SetupEnd, SetupSink, SetupStep, WorkEnv};
use crate::untrusted::untrusted;

/// Each work dir's ports: `OVRA_PORT` to `OVRA_PORT + 9`.
const PORT_BLOCK: u16 = 10;
/// Where blocks are handed out, first ports from here...
const FIRST_PORT: u16 = 41000;
/// ...to the block that ends here.
const LAST_PORT: u16 = 48999;

/// A new worktree waits while the data folder's volume has less free.
const MIN_FREE_BYTES: u64 = 5 * 1024 * 1024 * 1024;
/// How often a worker that waits for disk space asks again.
const DISK_RECHECK: Duration = Duration::from_secs(60);

/// The lines of a step's output a worker's status keeps.
const LOG_LINES: usize = 50;

/// A worktree's size is counted at most this often...
const USAGE_EVERY: Duration = Duration::from_secs(60);
/// ...walking for at most this long.
const USAGE_BUDGET: Duration = Duration::from_secs(2);

/// What a worker's worktree needs beyond its [`Worker`](crate::protocol::orchestration::Worker)
/// record, kept with its task.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Prep {
    pub(super) session: SessionId,
    /// The first of its [`PORT_BLOCK`] ports; freed with the record.
    pub(super) port: u16,
    /// The snapshot its worktree starts from.
    base: String,
    /// What `.worktreeinclude` copied in, which does not block removal.
    #[serde(default)]
    pub(super) included: Vec<IncludedFile>,
    /// Its worktree exists and is locked.
    pub(super) made: bool,
    /// Its setup succeeded, was skipped or has no steps: the agent may start.
    pub(super) ready: bool,
    /// Ovra's words for its first message: what went wrong before it.
    #[serde(default)]
    pub(super) note: Option<String>,
    /// Its copies of linked repositories (`docs/specs/multi-repo.md`), in
    /// the order of `Worker::repos`.
    #[serde(default)]
    pub(super) linked: Vec<super::repos::Kept>,
    /// When its size was last counted.
    #[serde(skip)]
    counted: Option<Instant>,
    /// When the free disk space was last asked for it, and whether that
    /// is being asked now.
    #[serde(skip)]
    pub(super) disk_checked: Option<Instant>,
    #[serde(skip)]
    disk_checking: bool,
}

impl Prep {
    /// The snapshot its worktree starts from.
    pub(super) fn base(&self) -> &str {
        &self.base
    }

    pub(super) fn new(session: SessionId, port: u16, base: String) -> Self {
        Self {
            session,
            port,
            base,
            included: Vec::new(),
            made: false,
            ready: false,
            note: None,
            linked: Vec::new(),
            counted: None,
            disk_checked: None,
            disk_checking: false,
        }
    }
}

/// At most this many copied paths are in a worker's record.
const INCLUDED_SHOWN: usize = 100;

/// The paths of `included` a worker's record shows: shallowest first, so
/// that a `.env` is not lost among a cloned folder's files.
pub(super) fn shown(included: &[IncludedFile]) -> Vec<String> {
    let mut paths: Vec<&str> = included.iter().map(|f| f.path.as_str()).collect();
    paths.sort_by_key(|p| (p.matches('/').count(), *p));
    paths.truncate(INCLUDED_SHOWN);
    paths.into_iter().map(str::to_owned).collect()
}

/// A worktree made by [`make`].
pub(super) struct Made {
    pub(super) path: PathBuf,
    pub(super) branch: String,
    pub(super) base: String,
    pub(super) included: Vec<IncludedFile>,
    pub(super) note: Option<String>,
}

/// What code in the worker's worktree `dir` is told about it: its ports
/// and both roots, for its agent's and its pod's sandbox. `None` for the
/// main checkout and folders no worker has.
pub(crate) fn work_env(core: &Core, dir: &Path) -> Option<WorkEnv> {
    let state = core.orchestration_state().lock();
    let worker = state.tasks.iter().find_map(|t| {
        let worker = t.workers.iter().find(|w| Path::new(&w.worktree) == dir)?;
        let prep = t.prep.iter().find(|p| p.session == worker.session)?;
        Some((t.project.clone(), prep.port))
    });
    let (project, port) = worker.or_else(|| super::ready::at(&state, dir))?;
    drop(state);
    let main_root = core.root(&project).ok()?;
    Some(WorkEnv {
        port,
        worktree_root: dir.to_owned(),
        main_root,
    })
}

/// The first free block of ports, or `None` when all are taken.
pub(super) fn free_port(state: &State) -> Option<u16> {
    let taken: std::collections::BTreeSet<u16> = state
        .tasks
        .iter()
        .flat_map(tasks::Entry::ports)
        .chain(super::ready::ports(state))
        .collect();
    (FIRST_PORT..=LAST_PORT - (PORT_BLOCK - 1))
        .step_by(PORT_BLOCK.into())
        .find(|p| !taken.contains(p))
}

/// Why a new worktree in `dir` must wait, if the volume is low; unknown
/// free space waits for nothing.
pub(super) async fn low_disk(core: &Core, dir: &Path) -> Option<String> {
    let free = core.worktrees().free_space(dir.to_owned()).await.ok()?;
    (free < MIN_FREE_BYTES).then(|| {
        format!(
            "waits for disk space: the volume of Ovra's data folder has {} free, and a new \
             worktree needs at least 5 GiB",
            gib(free)
        )
    })
}

fn gib(bytes: u64) -> String {
    let tenths = bytes / (1024 * 1024 * 1024 / 10);
    format!("{}.{} GiB", tenths / 10, tenths % 10)
}

/// Makes the worktree at `dir` on `branch` from `base`, locks it against
/// the person's `git worktree prune` and copies in what `.worktreeinclude`
/// lists.
pub(super) async fn make(
    core: &Core,
    root: &Path,
    dir: PathBuf,
    branch: String,
    base: String,
    reason: String,
) -> Result<Made> {
    let worktrees = core.worktrees();
    let info = worktrees.create(root.to_owned(), dir, branch, base).await?;
    // A worktree that cannot be locked still works; the lock only guards
    // it against the person's own git commands.
    let _ = worktrees
        .lock(root.to_owned(), info.path.clone(), reason)
        .await;
    let (included, note) = match worktrees.include(root.to_owned(), info.path.clone()).await {
        Ok(included) => (included.copied, None),
        Err(err) if err.code == ErrorCode::Unavailable => (Vec::new(), None),
        Err(err) => (
            Vec::new(),
            Some(format!(
                "Ovra: the files .worktreeinclude lists could not be copied into this worktree \
                 ({}).",
                err.message
            )),
        ),
    };
    Ok(Made {
        path: info.path,
        branch: info.branch,
        base: info.base,
        included,
        note,
    })
}

/// The worker `session`'s task, worker and record, changed by `f` under
/// the lock and saved; `None` if it is not a worker with a record.
fn with_prep<T>(
    core: &Core,
    session: &SessionId,
    f: impl FnOnce(&mut tasks::Entry, usize, usize) -> T,
) -> Option<T> {
    let state = core.orchestration_state();
    let mut guard = state.lock();
    let task = guard.tasks.iter_mut().find(|t| t.has_session(session))?;
    let worker = task.workers.iter().position(|w| &w.session == session)?;
    let prep = task.prep.iter().position(|p| &p.session == session)?;
    let out = f(task, worker, prep);
    state.save(&guard);
    Some(out)
}

fn changed(core: &Core, project: &ProjectId, task: &crate::protocol::orchestration::TaskId) {
    core.emit(OrchestrationEvent::Changed {
        project: project.clone(),
        task: task.clone(),
    });
}

/// Whether `session` is a worker whose setup failed and waits for a retry.
pub(super) fn failed(state: &State, session: &SessionId) -> bool {
    state
        .tasks
        .iter()
        .flat_map(|t| &t.workers)
        .any(|w| &w.session == session && w.setup.as_ref().is_some_and(|s| s.failed.is_some()))
}

/// Whether the queued worker `session` still has its worktree to prepare.
pub(super) fn pending(state: &State, session: &SessionId) -> Option<bool> {
    let prep = state
        .tasks
        .iter()
        .flat_map(|t| &t.prep)
        .find(|p| &p.session == session)?;
    Some(!(prep.made && prep.ready))
}

/// Whether `session` is a worker whose worktree is not made yet.
pub(super) fn unmade(core: &Core, session: &SessionId) -> bool {
    let state = core.orchestration_state();
    let guard = state.lock();
    guard
        .tasks
        .iter()
        .flat_map(|t| &t.prep)
        .any(|p| &p.session == session && !p.made)
}

/// Whether the queued worker `session` waits for disk space; asks again
/// in the background when it is time.
pub(super) fn waits_for_disk(core: &Core, state: &mut State, session: &SessionId) -> bool {
    let Some(task) = state.tasks.iter_mut().find(|t| t.has_session(session)) else {
        return false;
    };
    if !task
        .workers
        .iter()
        .any(|w| &w.session == session && w.waiting.is_some())
    {
        return false;
    }
    let Some(prep) = task.prep.iter_mut().find(|p| &p.session == session) else {
        return false;
    };
    let due = prep
        .disk_checked
        .is_none_or(|at| at.elapsed() >= DISK_RECHECK);
    if due && !prep.disk_checking {
        prep.disk_checking = true;
        let (core, session) = (core.clone(), session.clone());
        tokio::spawn(async move { recheck_disk(&core, &session).await });
    }
    true
}

async fn recheck_disk(core: &Core, session: &SessionId) {
    let Some(dir) = core.orchestration_state().worktrees_dir.clone() else {
        return;
    };
    let low = low_disk(core, &dir).await;
    let done = with_prep(core, session, |task, w, p| {
        task.prep[p].disk_checking = false;
        task.prep[p].disk_checked = Some(Instant::now());
        let cleared = low.is_none() && task.workers[w].waiting.take().is_some();
        if let Some(low) = &low {
            task.workers[w].waiting = Some(low.clone());
        }
        (task.project.clone(), task.id.clone(), cleared)
    });
    if let Some((project, task, true)) = done {
        changed(core, &project, &task);
        slots::start_queued(core, &project);
    }
}

/// Moves the waiting worker `session` to `preparing` and prepares it in
/// the background; the handle ends with [`launch`]'s result.
pub(super) fn begin(core: &Core, state: &mut State, session: &SessionId) -> Option<Launching> {
    let sessions = core.sessions();
    if !sessions.wait(session, AgentStatus::Preparing) {
        return None;
    }
    if let Some(told) = sessions.told(session, AgentStatus::Preparing) {
        core.emit(told);
    }
    Some(spawn_launch(core, state, session))
}

/// A worker being prepared: [`launch`] in a task of its own, so that it
/// goes on if whoever waits for it goes away; a stop aborts it.
pub(super) type Launching = tokio::task::JoinHandle<Result<()>>;

/// Prepares the `preparing` worker `session` in a task of its own.
pub(super) fn spawn_launch(core: &Core, state: &mut State, session: &SessionId) -> Launching {
    let (task_core, id) = (core.clone(), session.clone());
    let handle = tokio::spawn(async move {
        let result = launch(&task_core, &id).await;
        task_core.orchestration_state().lock().setups.remove(&id);
        result
    });
    state.setups.insert(session.clone(), handle.abort_handle());
    handle
}

/// What a [`Launching`] ended with.
pub(super) async fn joined(handle: Launching) -> Result<()> {
    handle
        .await
        .unwrap_or_else(|_| Err(conflict("the worker was stopped while it was prepared")))
}

/// Stops preparing `session`, which ended.
pub(super) fn abort(core: &Core, session: &SessionId) {
    if let Some(handle) = core.orchestration_state().lock().setups.remove(session) {
        handle.abort();
    }
}

/// Makes the `preparing` worker's worktree ready, then starts its agent;
/// a failed setup step leaves it `preparing` with the failure in its
/// status and answers which step failed, with the end of its log.
async fn launch(core: &Core, session: &SessionId) -> Result<()> {
    let Some((project, prep, worker)) = with_prep(core, session, |t, w, p| {
        (t.project.clone(), t.prep[p].clone(), t.workers[w].clone())
    }) else {
        return Err(conflict("this worker is not known"));
    };
    let root = core.root(&project)?;
    let dir = PathBuf::from(&worker.worktree);
    if !prep.made {
        let reason = format!("Ovra: {}", worker.branch.trim_start_matches("ovra/"));
        // A task that waited for another's keep starts from the project
        // as it is now, or not at all: without it, it would miss the kept
        // changes it waited for.
        let base = match super::after::fresh_base(core, session, &root, &dir).await {
            Ok(fresh) => fresh.unwrap_or_else(|| prep.base.clone()),
            Err(err) => {
                let host = AgentHost::new(
                    session.clone(),
                    project,
                    core.sessions().clone(),
                    core.sink(),
                );
                host.status(AgentStatus::Failed {
                    message: format!("the project could not be read: {}", err.message),
                });
                return Err(err);
            }
        };
        let made = make(
            core,
            &root,
            dir.clone(),
            worker.branch.clone(),
            base,
            reason,
        )
        .await;
        let made = match made {
            Ok(made) => made,
            Err(err) => {
                let host = AgentHost::new(
                    session.clone(),
                    project,
                    core.sessions().clone(),
                    core.sink(),
                );
                host.status(AgentStatus::Failed {
                    message: format!("its worktree could not be made: {}", err.message),
                });
                return Err(err);
            }
        };
        with_prep(core, session, |t, w, p| {
            t.workers[w].included = shown(&made.included);
            let prep = &mut t.prep[p];
            prep.made = true;
            prep.included = made.included;
            prep.note = made.note;
        });
    }
    if !prep.ready {
        run_setup(core, &project, session, &root, &dir).await?;
    }
    start(core, session).await
}

/// Reads the worktree's `.ovra/worktree.json` and runs its steps. A
/// broken file runs nothing and is said in the first message instead.
async fn run_setup(
    core: &Core,
    project: &ProjectId,
    session: &SessionId,
    root: &Path,
    dir: &Path,
) -> Result<()> {
    let steps = match gate(core, project, dir).await {
        Gate::Steps(steps) => steps,
        Gate::Broken(why) => {
            let note = format!("Ovra: this worktree was not set up, because {why}");
            with_prep(core, session, |t, _, p| {
                let prep = &mut t.prep[p];
                prep.ready = true;
                prep.note = Some(
                    prep.note
                        .take()
                        .map_or(note.clone(), |n| format!("{n}\n{note}")),
                );
            });
            return Ok(());
        }
        Gate::NotAllowed(allow) => return not_allowed(core, session, allow),
    };
    if steps.0.is_empty() {
        with_prep(core, session, |t, _, p| t.prep[p].ready = true);
        return Ok(());
    }
    let port = with_prep(core, session, |t, _, p| t.prep[p].port).unwrap_or(FIRST_PORT);
    let commands = steps.commands();
    let lines = steps.lines(dir, root, port);
    let sink = Arc::new(Progress {
        core: core.downgrade(),
        session: session.clone(),
        commands: commands.clone(),
        log: Mutex::default(),
    });
    let end = crate::servers::run_steps(
        core,
        project,
        Some(session),
        dir.to_owned(),
        lines,
        sink.clone(),
    )
    .await;
    let why = match end {
        Ok(SetupEnd::Done) => None,
        Ok(SetupEnd::Failed { step, code, reason }) => {
            let why = match (reason, code) {
                (Some(reason), _) => format!("could not start: {reason}"),
                (None, Some(code)) => format!("exited with code {code}"),
                (None, None) => "was ended by a signal".to_owned(),
            };
            Some((step, why))
        }
        Ok(SetupEnd::TimedOut { step }) => Some((step, "ran longer than its timeout".to_owned())),
        Err(err) => Some((0, format!("could not run: {}", err.message))),
    };
    let Some((step, why)) = why else {
        let done = with_prep(core, session, |t, w, p| {
            t.prep[p].ready = true;
            t.workers[w].setup = None;
            (t.project.clone(), t.id.clone())
        });
        if let Some((project, task)) = done {
            changed(core, &project, &task);
        }
        return Ok(());
    };
    let log = std::mem::take(&mut *sink.lock_log());
    let step = step.min(commands.len().saturating_sub(1));
    let progress = SetupProgress {
        step: u32::try_from(step).unwrap_or(u32::MAX),
        steps: u32::try_from(commands.len()).unwrap_or(u32::MAX),
        command: commands[step].clone(),
        log: log.clone(),
        failed: Some(why.clone()),
        allow: None,
    };
    let found = with_prep(core, session, |t, w, _| {
        t.workers[w].setup = Some(progress);
        (t.project.clone(), t.id.clone(), t.workers[w].name.clone())
    });
    let Some((project, task, name)) = found else {
        return Err(conflict("this worker is not known"));
    };
    changed(core, &project, &task);
    let failure = format!(
        "could not be set up: step {} of {} ({}) {why}",
        step + 1,
        commands.len(),
        commands[step]
    );
    let output = untrusted("setup", &log.join("\n"));
    let next = "Call spawn_agent with its name again to retry the setup, or also with \
                skip_setup to start it without, or tell the person.";
    tasks::tell_coordinator(
        core,
        session,
        &format!("{failure}; its output ended with {output}\n{next}"),
    );
    Err(conflict(format!(
        "worker {name} (agent_id {}) did not start: its worktree {failure}. The last lines of \
         its output:\n{output}\n{next}",
        session.0
    )))
}

/// Setup steps that may run: only [`gate`] makes them, so every way a
/// copy is set up (a worker's, the copy made ahead) checks that the person
/// allowed them.
pub(super) struct Allowed(Vec<setup::SetupDef>);

impl Allowed {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Each step's program and arguments, joined with spaces, for people.
    pub(super) fn commands(&self) -> Vec<String> {
        self.0.iter().map(|s| s.command.join(" ")).collect()
    }

    /// The steps as command lines in the copy `dir` of `root`, with the
    /// first of its ports.
    pub(super) fn lines(self, dir: &Path, root: &Path, port: u16) -> Vec<SetupStep> {
        self.0
            .into_iter()
            .map(|def| SetupStep {
                line: step_line(&def.command, dir, root, port),
                timeout: def.timeout,
            })
            .collect()
    }
}

/// What a copy's `.ovra/worktree.json` lets run.
pub(super) enum Gate {
    /// Allowed (or none: nothing to run).
    Steps(Allowed),
    /// The file cannot be used, in words for people.
    Broken(String),
    /// Never allowed in this project, or changed since the person allowed
    /// it.
    NotAllowed(SetupAllow),
}

/// The setup of the copy `dir` of `project`: a setup runs the project's own
/// commands before any agent decides anything, without a sandbox where
/// there is none, so a cloned repository or a pulled commit must not run
/// one the person never saw. It runs only while its fingerprint (the file
/// and every file its steps name, [`setup_fingerprint`]) is the one the
/// person allowed (from Orca's setup trust by hash, item G4 of the
/// 2026-12-11 comparison).
pub(super) async fn gate(core: &Core, project: &ProjectId, dir: &Path) -> Gate {
    // One read: the steps that run are the bytes the fingerprint covers.
    let text = match read_text(core, dir).await {
        Ok(Some(text)) => text,
        Ok(None) => return Gate::Steps(Allowed(Vec::new())),
        Err(why) => return Gate::Broken(why),
    };
    let steps = match setup::parse(&text) {
        Ok(steps) => steps,
        Err(why) => return Gate::Broken(why),
    };
    if steps.is_empty() {
        return Gate::Steps(Allowed(steps));
    }
    let Some(fingerprint) = setup_fingerprint(core, dir, &text, &steps).await else {
        return Gate::Broken("a file its steps name could not be read whole".to_owned());
    };
    if super::ready::allowed(core, project).as_deref() == Some(fingerprint.as_str()) {
        return Gate::Steps(Allowed(steps));
    }
    Gate::NotAllowed(SetupAllow {
        fingerprint,
        commands: steps.iter().map(|s| step_shown(&s.command)).collect(),
    })
}

/// A step as one line for the person to allow: arguments that hold a
/// space, a quote or a backslash are quoted, and control and bidi
/// characters escaped, so no argument can pass for two, hide a part or fake
/// another step.
fn step_shown(command: &[String]) -> String {
    let word = |w: &String| {
        let mut out = String::new();
        for c in w.chars() {
            match c {
                '"' | '\\' => {
                    out.push('\\');
                    out.push(c);
                }
                c if c.is_control() || is_bidi(c) => {
                    out.push_str(&c.escape_unicode().to_string());
                }
                c => out.push(c),
            }
        }
        if out.is_empty() || out.contains(char::is_whitespace) || out != *w {
            format!("\"{out}\"")
        } else {
            out
        }
    };
    command.iter().map(word).collect::<Vec<_>>().join(" ")
}

/// Characters that reorder the text around them, take no room or break
/// the line.
fn is_bidi(c: char) -> bool {
    matches!(
        c,
        '\u{061c}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{2069}'
            | '\u{feff}'
    )
}

/// SHA-256 over the setup file's `text` and every path of `dir` a step
/// names (`setup::named_paths`): a file's whole bytes, however large; a
/// folder or link inside the copy by where it leads in the copy, so every
/// copy of the same commit agrees; a link out of the copy by its target
/// and, for a file, the target's bytes. Each part is length-prefixed, so
/// no file can pass for another; a path that names nothing is a word, not
/// part of it. `None` when a named file could not be read whole: nothing
/// that was not read can be allowed.
pub(super) async fn setup_fingerprint(
    core: &Core,
    dir: &Path,
    text: &str,
    steps: &[setup::SetupDef],
) -> Option<String> {
    use sha2::{Digest as _, Sha256};
    let fs = core.fs_service();
    let real = |path: &Path| fs.real_path(path.to_string_lossy().into_owned());
    let base = real(dir).await.map_or_else(|_| dir.to_owned(), |r| r.path);
    let mut hash = Sha256::new();
    let field = |hash: &mut Sha256, bytes: &[u8]| {
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    };
    hash.update(b"ovra-setup-v3\0");
    field(&mut hash, text.as_bytes());
    for path in setup::named_paths(steps) {
        match file_digest(core, dir, &path).await {
            Read::File(digest) => {
                field(&mut hash, path.as_str().as_bytes());
                hash.update(b"file\0");
                field(&mut hash, &digest);
                continue;
            }
            Read::Missing => continue,
            Read::Broken => return None,
            Read::NotFile => {}
        }
        let to = match real(&path.under(dir)).await {
            Ok(to) => to,
            // A link that leads nowhere runs nothing.
            Err(e) if e.code == ErrorCode::NotFound => continue,
            Err(_) => return None,
        };
        field(&mut hash, path.as_str().as_bytes());
        let flags = [u8::from(to.folder), u8::from(to.file)];
        if let Ok(inside) = to.path.strip_prefix(&base) {
            // A file of the copy is read through its links; one that was
            // not is not allowed by its name.
            if to.file {
                return None;
            }
            hash.update(b"inside\0");
            field(&mut hash, inside.to_string_lossy().as_bytes());
            hash.update(flags);
            continue;
        }
        hash.update(b"outside\0");
        field(&mut hash, to.path.to_string_lossy().as_bytes());
        hash.update(flags);
        if to.file {
            let (Some(parent), Some(name)) = (to.path.parent(), to.path.file_name()) else {
                return None;
            };
            let name = RelPath::parse(&name.to_string_lossy()).ok()?;
            match file_digest(core, parent, &name).await {
                Read::File(digest) => field(&mut hash, &digest),
                _ => return None,
            }
        }
    }
    Some(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// What reading a named path whole gave.
enum Read {
    /// SHA-256 over its size, bytes and the count read.
    File([u8; 32]),
    Missing,
    /// Not a plain file of the root: a folder, a link out of it.
    NotFile,
    /// It failed part way: what was not read cannot be allowed.
    Broken,
}

/// Hashes the file `path` of `root` in parts, so no file is held whole.
async fn file_digest(core: &Core, root: &Path, path: &RelPath) -> Read {
    use sha2::{Digest as _, Sha256};
    const CHUNK: u64 = 1 << 20;
    let fs = core.fs_service();
    let part = |at: u64| fs.read_part(root.to_owned(), path.clone(), at, CHUNK);
    let (mut bytes, size) = match part(0).await {
        Ok(first) => first,
        Err(e) if e.code == ErrorCode::NotFound => return Read::Missing,
        // Not a plain file, or a link out of the root: counted by where it
        // leads. Any other failure is a file that was not read.
        Err(e) if matches!(e.code, ErrorCode::BadRequest | ErrorCode::Forbidden) => {
            return Read::NotFile;
        }
        Err(_) => return Read::Broken,
    };
    let mut hash = Sha256::new();
    hash.update(size.to_le_bytes());
    let mut read = 0u64;
    loop {
        read += bytes.len() as u64;
        hash.update(&bytes);
        if bytes.is_empty() || read >= size {
            break;
        }
        bytes = match part(read).await {
            Ok((bytes, _)) => bytes,
            Err(_) => return Read::Broken,
        };
    }
    // A file that changed while it was read differs too.
    hash.update(read.to_le_bytes());
    Read::File(hash.finalize().into())
}

/// A worker's setup that was not allowed: it does not start, and its row
/// shows the steps with Allow; its lead hears why, as for a failed step.
fn not_allowed(core: &Core, session: &SessionId, allow: SetupAllow) -> Result<()> {
    let commands = allow.commands.clone();
    let progress = SetupProgress {
        step: 0,
        steps: u32::try_from(commands.len()).unwrap_or(u32::MAX),
        command: commands.first().cloned().unwrap_or_default(),
        log: Vec::new(),
        failed: Some(NOT_ALLOWED.to_owned()),
        allow: Some(allow),
    };
    let found = with_prep(core, session, |t, w, _| {
        t.workers[w].setup = Some(progress);
        (t.project.clone(), t.id.clone(), t.workers[w].name.clone())
    });
    let Some((project, task, name)) = found else {
        return Err(conflict("this worker is not known"));
    };
    changed(core, &project, &task);
    let steps = untrusted("setup steps", &commands.join("\n"));
    let next = "Call spawn_agent with its name and skip_setup to start it without them, or tell \
                the person: only they allow a project's setup.";
    tasks::tell_coordinator(
        core,
        session,
        &format!("its copy's setup steps {NOT_ALLOWED}: {steps}\n{next}"),
    );
    Err(conflict(format!(
        "worker {name} (agent_id {}) did not start: its copy's setup steps {NOT_ALLOWED}: \
         {steps}\n{next}",
        session.0
    )))
}

/// Why setup steps did not run, after "Step 1 of 2 (...)" or "its setup".
const NOT_ALLOWED: &str =
    "were never allowed in this project, or changed since they were, so none ran";

/// The person's Allow of the setup steps of `session`'s copy they saw as
/// `fingerprint`: refused when the copy's setup is another now. Answers the
/// project's other workers that wait on these very steps, which the Allow
/// covers too, so the person allows a setup once, not once per part.
pub(super) async fn allow_setup(
    core: &Core,
    session: &SessionId,
    fingerprint: &str,
) -> Result<Vec<SessionId>> {
    let found = with_prep(core, session, |t, w, _| {
        (t.project.clone(), PathBuf::from(&t.workers[w].worktree))
    });
    let Some((project, dir)) = found else {
        return Err(conflict("this worker is not known"));
    };
    match gate(core, &project, &dir).await {
        Gate::NotAllowed(now) if now.fingerprint == fingerprint => {
            super::ready::allow(core, &project, fingerprint.to_owned());
        }
        Gate::Steps(_) => {}
        _ => {
            return Err(conflict(
                "the setup steps changed since you saw them; look at them again",
            ));
        }
    }
    let state = core.orchestration_state();
    let guard = state.lock();
    let waiting = guard.tasks.iter().filter(|t| t.project == project);
    Ok(waiting
        .flat_map(|t| t.workers.iter())
        .filter(|w| &w.session != session)
        .filter(|w| {
            let allow = w.setup.as_ref().and_then(|s| s.allow.as_ref());
            allow.is_some_and(|a| a.fingerprint == fingerprint)
        })
        .map(|w| w.session.clone())
        .collect())
}

/// The worktree's setup steps, or why the file cannot be used.
pub(super) async fn read(
    core: &Core,
    dir: &Path,
) -> std::result::Result<Vec<setup::SetupDef>, String> {
    match read_text(core, dir).await? {
        Some(text) => setup::parse(&text),
        None => Ok(Vec::new()),
    }
}

/// The worktree's setup file as text; `None` without one.
async fn read_text(core: &Core, dir: &Path) -> std::result::Result<Option<String>, String> {
    let path = RelPath::parse(setup::FILE).map_err(|e| e.message)?;
    match core.fs_service().read_file(dir.to_owned(), path).await {
        Ok(file) => match file.body {
            FileBody::Text { text } => Ok(Some(text)),
            _ => Err(format!("{} is not a text file", setup::FILE)),
        },
        Err(e) if e.code == ErrorCode::NotFound => Ok(None),
        Err(e) => Err(format!("{} could not be read: {}", setup::FILE, e.message)),
    }
}

/// A setup step's command line: no shell, in the worktree, with the
/// roots and the first of its ports.
fn step_line(command: &[String], dir: &Path, root: &Path, port: u16) -> CommandLine {
    let var = |k: &str, v: OsString| (OsString::from(k), Some(v));
    CommandLine {
        program: PathBuf::from(&command[0]),
        args: command[1..].iter().map(OsString::from).collect(),
        env: vec![
            var("OVRA_WORKTREE_ROOT", dir.as_os_str().to_owned()),
            var("OVRA_MAIN_ROOT", root.as_os_str().to_owned()),
            var("OVRA_PORT", port.to_string().into()),
        ],
        cwd: dir.to_owned(),
    }
}

/// Puts a running setup's step and log in its worker's status.
#[derive(Debug)]
struct Progress {
    core: WeakCore,
    session: SessionId,
    commands: Vec<String>,
    log: Mutex<Vec<String>>,
}

impl Progress {
    fn lock_log(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        self.log
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn show(&self, index: usize) {
        let Some(core) = self.core.upgrade() else {
            return;
        };
        let progress = SetupProgress {
            step: u32::try_from(index).unwrap_or(u32::MAX),
            steps: u32::try_from(self.commands.len()).unwrap_or(u32::MAX),
            command: self.commands.get(index).cloned().unwrap_or_default(),
            log: self.lock_log().clone(),
            failed: None,
            allow: None,
        };
        let shown = with_prep(&core, &self.session, |t, w, _| {
            t.workers[w].setup = Some(progress);
            (t.project.clone(), t.id.clone())
        });
        if let Some((project, task)) = shown {
            changed(&core, &project, &task);
        }
    }
}

impl SetupSink for Progress {
    fn step(&self, index: usize) {
        self.lock_log().clear();
        self.show(index);
    }

    fn output(&self, index: usize, lines: Vec<String>) {
        {
            let mut log = self.lock_log();
            log.extend(lines);
            let extra = log.len().saturating_sub(LOG_LINES);
            log.drain(..extra);
        }
        self.show(index);
    }
}

/// Starts the agent of the prepared worker `session`, with Ovra's note
/// first if something went wrong before.
async fn start(core: &Core, session: &SessionId) -> Result<()> {
    let note = with_prep(core, session, |t, _, p| t.prep[p].note.take()).flatten();
    let Some(mut parts) = core.sessions().take_waiting(session) else {
        return Err(conflict("the worker was stopped while it was prepared"));
    };
    if let Some(note) = note {
        parts.insert(0, (note, MessageFrom::Ovra));
    }
    agents::start_queued(&core.agents_ctx(), session.clone(), parts).await?;
    count_disk(core, session);
    Ok(())
}

/// The person's Retry, or with `skip` their Start anyway, of a worker
/// whose setup failed; the coordinator's is `spawn_agent` again. Prepares
/// it again now if there is room, else it waits `queued`. `Some` while
/// it is prepared.
pub(super) fn retry(core: &Core, session: &SessionId, skip: bool) -> Result<Option<Launching>> {
    let limit = slots::limit(core);
    let state = core.orchestration_state();
    let mut guard = state.lock();
    if !failed(&guard, session) {
        return Err(conflict(
            "only a worker whose setup failed can retry it or start without it",
        ));
    }
    let project = core.sessions().find(session, |s| s.info().project)?;
    let room = slots::count(core, &guard, &project).0 < limit;
    for task in &mut guard.tasks {
        for worker in task.workers.iter_mut().filter(|w| &w.session == session) {
            worker.setup = None;
        }
        for prep in task.prep.iter_mut().filter(|p| &p.session == session) {
            prep.ready |= skip;
        }
    }
    let task = guard
        .tasks
        .iter()
        .find(|t| t.has_session(session))
        .map(|t| t.id.clone());
    state.save(&guard);
    let launching = if room {
        Some(spawn_launch(core, &mut guard, session))
    } else {
        core.sessions().wait(session, AgentStatus::Queued);
        if let Some(told) = core.sessions().told(session, AgentStatus::Queued) {
            core.emit(told);
        }
        None
    };
    drop(guard);
    if let Some(task) = task {
        changed(core, &project, &task);
    }
    Ok(launching)
}

/// Counts the worker's worktree in the background, unless it was counted
/// within the last minute.
pub(super) fn count_disk(core: &Core, session: &SessionId) {
    let due = with_prep(core, session, |t, w, p| {
        let prep = &mut t.prep[p];
        let due = prep.made && prep.counted.is_none_or(|at| at.elapsed() >= USAGE_EVERY);
        if due {
            prep.counted = Some(Instant::now());
        }
        due.then(|| PathBuf::from(&t.workers[w].worktree))
    })
    .flatten();
    let (Some(dir), Ok(runtime)) = (due, tokio::runtime::Handle::try_current()) else {
        return;
    };
    let (core, session) = (core.clone(), session.clone());
    runtime.spawn(async move {
        let Ok(disk) = core.worktrees().usage(dir, USAGE_BUDGET).await else {
            return;
        };
        let shown = with_prep(&core, &session, |t, w, _| {
            let worker = &mut t.workers[w];
            let new = worker.disk != Some(disk);
            worker.disk = Some(disk);
            new.then(|| (t.project.clone(), t.id.clone()))
        })
        .flatten();
        if let Some((project, task)) = shown {
            changed(&core, &project, &task);
        }
    });
}

/// Folders under the project's copies folders that no task knows, with
/// their size; Ovra never removes them on its own.
pub(super) async fn leftovers(core: &Core, project: &ProjectId) -> Result<Vec<Leftover>> {
    core.project_store().get(project)?;
    let Some(dir) = core.orchestration_state().worktrees_dir.clone() else {
        return Ok(Vec::new());
    };
    // Copies made in the project (`docs/specs/copies-in-project.md`) and
    // older ones in Ovra's data folder.
    let in_project = core.root(project)?.join(COPIES_DIR);
    let known: BTreeSet<PathBuf> = {
        let state = core.orchestration_state();
        let guard = state.lock();
        let workers = guard.tasks.iter().flat_map(|t| &t.workers);
        // A worker still starting has its folder being made, under the
        // path `tasks::create_worker` gives it; one across repositories
        // has its copies of this project made under the same task and
        // name (task ids are unique across projects).
        let starting = guard.tasks.iter().flat_map(|t| {
            let own = dir.join(&t.project.0).join(&t.id.0);
            let here = dir.join(&project.0).join(&t.id.0);
            let inside = in_project.join(&t.id.0);
            t.starting_names()
                .flat_map(move |name| [own.join(name), here.join(name), inside.join(name)])
        });
        workers
            .flat_map(|w| {
                std::iter::once(PathBuf::from(&w.worktree))
                    .chain(w.repos.iter().map(|c| PathBuf::from(&c.worktree)))
            })
            .chain(starting)
            .chain(super::ready::dir(&guard, project))
            .collect()
    };
    let fs = core.fs_service();
    let folders = |listing: DirListing| {
        listing
            .entries
            .into_iter()
            .filter(|e| e.kind == EntryKind::Dir)
            .map(|e| e.name)
            .collect::<Vec<_>>()
    };
    let mut found = Vec::new();
    for under in [dir.join(&project.0), in_project] {
        let tasks = match fs.list_dir(under.clone(), RelPath::root()).await {
            Ok(listing) => folders(listing),
            Err(err) if err.code == ErrorCode::NotFound => continue,
            Err(err) => return Err(err),
        };
        for task in tasks {
            let Ok(rel) = RelPath::parse(&task) else {
                continue;
            };
            let Ok(listing) = fs.list_dir(under.clone(), rel).await else {
                continue;
            };
            for name in folders(listing) {
                let path = under.join(&task).join(name);
                if !known.contains(&path) {
                    found.push(path);
                }
            }
        }
    }
    let mut leftovers = Vec::new();
    for path in found {
        let disk = core
            .worktrees()
            .usage(path.clone(), USAGE_BUDGET)
            .await
            .ok();
        leftovers.push(Leftover {
            path: path.to_string_lossy().into_owned(),
            disk,
        });
    }
    Ok(leftovers)
}

/// Removes the leftover worktree at `path`, which must be one
/// [`leftovers`] lists: the person asked.
pub(super) async fn remove_leftover(core: &Core, project: &ProjectId, path: &str) -> Result<()> {
    let listed = leftovers(core, project).await?;
    if !listed.iter().any(|l| l.path == path) {
        return Err(crate::protocol::ProtocolError::new(
            ErrorCode::NotFound,
            format!("{path} is not a leftover worktree of this project"),
        ));
    }
    let root = core.root(project)?;
    // No task knows the folder, so no record says what .worktreeinclude
    // copied into it: such files count as the worker's and keep it.
    let removed = tasks::remove(core, &root, PathBuf::from(path), Vec::new()).await;
    removed.map_err(|mut err| {
        if err.code == ErrorCode::Conflict {
            err.message = format!(
                "{}. Ovra has no record of what it copied into this folder, so it does not \
                 delete these files; if you do not need them, delete {path} yourself",
                err.message
            );
        }
        err
    })
}

#[cfg(test)]
mod tests;
