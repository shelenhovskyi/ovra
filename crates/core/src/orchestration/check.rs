//! The project's check before review (`docs/specs/review-check.md`): when a
//! worker asks for review, or a person's own agent ends a turn with changes
//! the check has not judged, the command in `.ovra/check.json` of the main
//! checkout runs once in the agent's workspace, in that workspace's pod
//! ([`crate::servers::run_steps`]), so it gets no more than the agent has.
//! `.ovra` is protected from agents in a sandbox; where the check would run
//! without one, below Auto, the person lets its command run first
//! ([`must_ask`]). A finished
//! result is saved with the review item, with the files it judged; its log
//! stays in memory, and the end of a run that did not pass is saved with it
//! (`SAVED_LINES`), so the person can read why it failed after a restart.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;

use super::review::{self, Entry};
use crate::Core;
use crate::core::WeakCore;
use crate::path::RelPath;
use crate::protocol::agents::{AgentStatus, SessionId, SessionMode};
use crate::protocol::fs::FileBody;
use crate::protocol::projects::ProjectId;
use crate::protocol::review::{
    ChangedBy, ReviewCheck, ReviewCheckState, ReviewEvent, ReviewId, ReviewState, SlowCheck,
};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{CommandLine, FsService, SetupEnd, SetupSink, SetupStep};

mod found;

/// Where a project defines its check.
pub(super) const FILE: &str = ".ovra/check.json";

/// The time limit when the file gives none.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(600);

/// The longest a check may be given.
const MAX_TIMEOUT: Duration = Duration::from_secs(3600);

/// The log keeps this many of the last lines...
const MAX_LINES: usize = 2000;

/// ...each cut to this many characters.
const MAX_LINE: usize = 2000;

/// A run that did not pass saves at most this many of its last lines...
const SAVED_LINES: usize = 400;

/// ...and at most this many bytes of them, so the saved review stays small.
const SAVED_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Def {
    command: Vec<String>,
    timeout: Duration,
    /// Ovra found it (`found`), the person defined none.
    found: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    command: Vec<String>,
    /// Seconds.
    timeout: Option<u64>,
}

/// A finished check, saved with its review item.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Saved {
    check: ReviewCheck,
    /// The look of the workspace it judged, if it could be read.
    tree: Option<String>,
    /// A check Ovra found, not the person's (`found`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    found: bool,
    /// The end of the output of a run that did not pass (`saved_tail`):
    /// why it failed outlives a restart, the in-memory log does not.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    log: Vec<String>,
}

impl Saved {
    /// Ovra may keep `entry`'s work by itself: the check passed on the
    /// workspace's look `now`, or it is one Ovra found and its runner could
    /// not run here.
    pub(super) async fn lets_keep(&self, core: &Core, entry: &Entry, now: Option<&String>) -> bool {
        self.check.state == ReviewCheckState::Passed
            && judged(core, entry, self.tree.as_ref(), now).await
            || self.found && self.check.state == ReviewCheckState::NotRun
    }
}

/// Whether the workspace's look `now` holds the files a check judged in
/// `then`. The sandbox's placeholders (empty protected files that stand
/// while a sandboxed process runs there, `protected::PLACEHOLDERS`) come
/// and go with the agent's and the check's processes: they change no file.
async fn judged(core: &Core, entry: &Entry, then: Option<&String>, now: Option<&String>) -> bool {
    let (Some(then), Some(now)) = (then, now) else {
        return false;
    };
    if then == now {
        return true;
    }
    let dir = &entry.workspace.dir;
    let worktrees = core.worktrees();
    for (from, to) in [(then, now), (now, then)] {
        let Ok(deltas) = worktrees.diff(dir.clone(), from.clone(), to.clone()).await else {
            return false;
        };
        // An empty placeholder one way is a deleted one the other way.
        if !deltas.iter().all(|d| {
            crate::protected::is_placeholder(d)
                || d.kind == crate::protocol::review::ChangeKind::Deleted
                    && crate::protected::PLACEHOLDERS.contains(&d.path.as_str())
        }) {
            return false;
        }
    }
    true
}

/// How many passed runs per project make its usual time.
const TIMES_KEPT: usize = 10;

/// A usual time needs this many passed runs.
const TIMES_NEEDED: usize = 3;

/// A run is slow when it takes this many times its usual time...
const SLOW_FACTOR: u64 = 2;

/// ...and at least this much longer, so a check of seconds stays quiet.
const SLOW_MARGIN: Duration = Duration::from_secs(30);

/// The latest passed runs' times of one project's check, in milliseconds,
/// oldest first; saved.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub(super) struct Times(VecDeque<u64>);

impl Times {
    /// The median of the kept runs, once there are enough of them.
    fn usual(&self) -> Option<Duration> {
        if self.0.len() < TIMES_NEEDED {
            return None;
        }
        let mut sorted: Vec<u64> = self.0.iter().copied().collect();
        sorted.sort_unstable();
        Some(Duration::from_millis(sorted[sorted.len() / 2]))
    }

    /// `took` next to the usual time, when it is far longer.
    fn slow(&self, took: Duration) -> Option<SlowCheck> {
        let usual = self.usual()?;
        (took >= usual * SLOW_FACTOR as u32 && took >= usual + SLOW_MARGIN).then(|| SlowCheck {
            took_secs: took.as_secs(),
            usual_secs: usual.as_secs().max(1),
        })
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    pub(super) fn add(&mut self, took: Duration) {
        self.0
            .push_back(u64::try_from(took.as_millis()).unwrap_or(u64::MAX));
        while self.0.len() > TIMES_KEPT {
            self.0.pop_front();
        }
    }
}

/// One run, kept per session: only its latest request counts.
#[derive(Debug)]
pub(super) struct Run {
    review: ReviewId,
    generation: u64,
    command: String,
    state: ReviewCheckState,
    detail: Option<String>,
    log: VecDeque<String>,
    /// Ovra found it (`found`).
    found: bool,
    /// Asked for during the worker's turn: it runs once the turn ends, so
    /// it judges the files the worker finished with.
    pending: Option<(Def, Entry)>,
    task: Option<tokio::task::AbortHandle>,
}

impl Run {
    /// Waiting for its turn to end, or running.
    fn unfinished(&self) -> bool {
        self.state == ReviewCheckState::Running
    }

    /// Unfinished, and judging `review`.
    pub(super) fn unfinished_for(&self, review: &ReviewId) -> bool {
        &self.review == review && self.unfinished()
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        // Dropping the run's future kills the running command.
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

/// Parses and checks the file's text, or says in words why it cannot be
/// used.
fn parse(text: &str) -> Result<Def, String> {
    let file: File = serde_json::from_str(text).map_err(|e| format!("{FILE}: {e}"))?;
    let at = |why: &str| format!("{FILE}: {why}");
    match file.command.first() {
        None => return Err(at("the command is empty")),
        Some(program) if program.is_empty() => return Err(at("the program is empty")),
        Some(_) if file.command.iter().any(|a| a.contains('\0')) => {
            return Err(at("the command contains a NUL byte"));
        }
        Some(_) => {}
    }
    let timeout = match file.timeout {
        None => DEFAULT_TIMEOUT,
        Some(0) => return Err(at("the timeout must be at least 1 second")),
        Some(secs) if secs > MAX_TIMEOUT.as_secs() => {
            return Err(at(&format!(
                "the timeout must be at most {} seconds",
                MAX_TIMEOUT.as_secs()
            )));
        }
        Some(secs) => Duration::from_secs(secs),
    };
    Ok(Def {
        command: file.command,
        timeout,
        found: false,
    })
}

/// The main checkout's check: the person's file, else the one Ovra finds;
/// `None` without either.
async fn read(fs: &dyn FsService, root: &Path) -> Result<Option<Def>, String> {
    let path = RelPath::parse(FILE).map_err(|e| e.message)?;
    match fs.read_file(root.to_path_buf(), path).await {
        Ok(file) => match file.body {
            FileBody::Text { text } => parse(&text).map(Some),
            _ => Err(format!("{FILE} is not a text file")),
        },
        Err(e) if e.code == ErrorCode::NotFound => {
            Ok(found::command(fs, root).await.map(|command| Def {
                command,
                timeout: DEFAULT_TIMEOUT,
                found: true,
            }))
        }
        Err(e) => Err(format!("{FILE} could not be read: {}", e.message)),
    }
}

/// Whether the main checkout at `root` has a check (the person's, or one
/// Ovra found); `Err` for a file that cannot be used.
pub(super) async fn defined(fs: &dyn FsService, root: &Path) -> Result<bool, String> {
    read(fs, root).await.map(|def| def.is_some())
}

/// Runs the project's check for `entry`, a worker's item it just asked to
/// have reviewed, in the background. An earlier run of that worker is
/// killed. Without a check nothing runs and nothing shows.
pub(super) async fn start(core: &Core, entry: &Entry) {
    let session = entry.session.clone();
    let root = match core.root(&entry.project) {
        Ok(root) => root,
        Err(_) => return,
    };
    let def = read(core.fs_service(), &root).await;
    // An ended or forgotten session no longer works on its files: no turn
    // end is coming to wait for.
    let idle = core
        .sessions()
        .find(&session, |s| {
            *s.status() == AgentStatus::Idle || s.status().is_ended()
        })
        .unwrap_or(true);
    let asks = match &def {
        Ok(Some(def)) => must_ask(core, entry, def),
        _ => false,
    };
    let cleared = if !matches!(def, Ok(Some(_))) {
        let saved = match &def {
            Err(_) => Some(Saved {
                check: ReviewCheck {
                    state: ReviewCheckState::Failed,
                    command: FILE.to_owned(),
                    detail: Some("the check file is broken".to_owned()),
                    stale: false,
                    slow: None,
                },
                tree: None,
                found: false,
                log: Vec::new(),
            }),
            _ => None,
        };
        save(core, &entry.id, saved)
    } else {
        false
    };
    let state = core.orchestration_state();
    let launch_now = {
        let mut guard = state.lock();
        guard.checks_made += 1;
        let generation = guard.checks_made;
        let run = |command: String, state, detail, log, found, pending| Run {
            review: entry.id.clone(),
            generation,
            command,
            state,
            detail,
            log,
            found,
            pending,
            task: None,
        };
        let (new, launch_now) = match def {
            Ok(None) => (None, None),
            Ok(Some(def)) if asks => {
                let command = def.command.join(" ");
                let asks = ReviewCheckState::Asks;
                (
                    Some(run(command, asks, None, VecDeque::new(), def.found, None)),
                    None,
                )
            }
            Ok(Some(def)) => {
                let command = def.command.join(" ");
                let found = def.found;
                let (pending, now) = if idle {
                    (None, Some((def, generation)))
                } else {
                    (Some((def, entry.clone())), None)
                };
                let running = ReviewCheckState::Running;
                (
                    Some(run(command, running, None, VecDeque::new(), found, pending)),
                    now,
                )
            }
            Err(why) => (
                Some(run(
                    FILE.to_owned(),
                    ReviewCheckState::Failed,
                    Some("the check file is broken".to_owned()),
                    VecDeque::from([why]),
                    false,
                    None,
                )),
                None,
            ),
        };
        let shown = new.is_some();
        // The earlier run, if any, is killed as it drops.
        let had = match new {
            Some(new) => guard.checks.insert(session.clone(), new).is_some(),
            None => guard.checks.remove(&session).is_some(),
        };
        if !shown && !had && !cleared {
            return;
        }
        launch_now
    };
    changed(core, entry);
    if let Some((def, generation)) = launch_now {
        launch(core, entry, def, generation);
    }
}

/// Whether `def` would run for `entry` on this computer as the person, with
/// no sandbox, for a task below Auto, and the person has not let it run in
/// this project yet (`docs/specs/review-check.md`, "Where it runs").
/// Agents can write `.ovra/check.json` and what it runs, so below Auto the
/// person sees the command once first.
fn must_ask(core: &Core, entry: &Entry, def: &Def) -> bool {
    if !crate::servers::steps_run_bare(core) {
        return false;
    }
    let level = core
        .sessions()
        .find(&entry.session, |s| s.info().access)
        .ok()
        .flatten();
    if level.is_some_and(crate::protocol::policy::AccessLevel::outside_sandbox) {
        return false;
    }
    let state = core.orchestration_state();
    let allowed = state
        .lock()
        .checks_allowed
        .contains(&(entry.project.clone(), def.command.clone()));
    !allowed
}

/// Lets the check `seen` run without a sandbox in `entry`'s project, when it
/// is the project's check now; then runs it as [`start`] does.
pub(super) async fn allow(core: &Core, entry: &Entry, seen: &str) -> Result<(), ProtocolError> {
    let root = core.root(&entry.project)?;
    let def = read(core.fs_service(), &root).await;
    let Ok(Some(def)) = def else {
        return Err(ProtocolError::new(
            ErrorCode::Conflict,
            "the project has no check to run now",
        ));
    };
    if !shows_plainly(seen) {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "the check's command cannot be shown plainly: change it in .ovra/check.json",
        ));
    }
    if def.command.join(" ") != seen {
        return Err(ProtocolError::new(
            ErrorCode::Conflict,
            "the check changed since you saw it: look at it again",
        ));
    }
    core.orchestration_state()
        .lock()
        .checks_allowed
        .insert((entry.project.clone(), def.command));
    start(core, entry).await;
    Ok(())
}

/// Whether `command` reads as it runs: no control, bidirectional or
/// invisible characters that could hide part of it.
fn shows_plainly(command: &str) -> bool {
    !command
        .chars()
        .any(|c| c.is_control() || crate::untrusted::hides_text(c))
}

/// Runs `def` for `entry` in the background as run `generation`.
fn launch(core: &Core, entry: &Entry, def: Def, generation: u64) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let step = SetupStep {
        line: CommandLine {
            program: PathBuf::from(&def.command[0]),
            args: def.command[1..].iter().map(Into::into).collect(),
            env: Vec::new(),
            cwd: entry.workspace.dir.clone(),
        },
        timeout: def.timeout,
    };
    let sink: Arc<dyn SetupSink> = Arc::new(Sink {
        core: core.downgrade(),
        session: entry.session.clone(),
        generation,
    });
    // In Activity, with or without a sandbox (`docs/specs/auto-level.md`).
    runtime.spawn(crate::audit::agent_text(
        core.clone(),
        entry.project.clone(),
        Some(entry.session.clone()),
        def.command.join(" "),
        |command| crate::protocol::audit::AuditEvent::CheckRan { command },
    ));
    let (core2, entry2) = (core.clone(), entry.clone());
    let task = runtime.spawn(async move {
        // What it judges: the workspace as the turn left it.
        let tree = review::listed(&core2, &entry2, None)
            .await
            .ok()
            .and_then(|(_, _, tree)| tree);
        // A direct session works in the main checkout, which has its own pod.
        let session = (entry2.mode != SessionMode::Direct).then_some(&entry2.session);
        let started = tokio::time::Instant::now();
        let end = crate::servers::run_steps(
            &core2,
            &entry2.project,
            session,
            entry2.workspace.dir.clone(),
            vec![step],
            sink,
        )
        .await;
        let ran = Ran {
            end,
            took: started.elapsed(),
            timeout: def.timeout,
        };
        finish(&core2, &entry2, generation, ran, tree);
    });
    let state = core.orchestration_state();
    let mut guard = state.lock();
    match guard.checks.get_mut(&entry.session) {
        Some(run) if run.generation == generation && run.unfinished() => {
            run.task = Some(task.abort_handle());
        }
        // Dropped or replaced while it was spawned.
        _ => task.abort(),
    }
}

/// How a run ended and how long it took.
struct Ran {
    end: Result<SetupEnd, ProtocolError>,
    took: Duration,
    timeout: Duration,
}

/// Records how the run `generation` ended, unless a newer one replaced it.
fn finish(core: &Core, entry: &Entry, generation: u64, ran: Ran, tree: Option<String>) {
    let Ran { end, took, timeout } = ran;
    // Only a run that went to its end says something about the time.
    let timed = matches!(
        end,
        Ok(SetupEnd::Done | SetupEnd::Failed { code: Some(_), .. })
    );
    let could_not_run = |code: Option<i32>| {
        let orchestration = core.orchestration_state();
        let guard = orchestration.lock();
        guard
            .checks
            .get(&entry.session)
            .filter(|run| run.generation == generation && run.found)
            .is_some_and(|run| {
                let command: Vec<String> = run.command.split(' ').map(str::to_owned).collect();
                let log: Vec<String> = run.log.iter().cloned().collect();
                code.is_none_or(|code| found::could_not_run(&command, code, &log))
            })
    };
    // A check Ovra found holds nothing when its runner could not run here
    // (missing, or it never started): it says so instead of "Failed". A
    // run that timed out or was killed failed.
    let missing = match &end {
        Ok(SetupEnd::Failed {
            code: Some(code), ..
        }) => could_not_run(Some(*code)),
        // Never started (the spawn failed); a run killed by a signal, or
        // whose pod died under it (servers' pods.rs says "the pod ended"),
        // failed.
        Ok(SetupEnd::Failed {
            code: None,
            reason: Some(reason),
            ..
        }) if reason != "the pod ended" => could_not_run(None),
        _ => false,
    };
    let (state, detail) = match end {
        _ if missing => (
            ReviewCheckState::NotRun,
            Some("its test runner could not run here".to_owned()),
        ),
        Ok(SetupEnd::Done) => (ReviewCheckState::Passed, None),
        Ok(SetupEnd::Failed {
            code: Some(code), ..
        }) => (ReviewCheckState::Failed, Some(format!("exit code {code}"))),
        Ok(SetupEnd::Failed {
            reason: Some(reason),
            ..
        }) => (
            ReviewCheckState::Failed,
            Some(format!("could not start: {reason}")),
        ),
        Ok(SetupEnd::Failed { .. }) => (
            ReviewCheckState::Failed,
            Some("ended by a signal".to_owned()),
        ),
        Ok(SetupEnd::TimedOut { .. }) => (
            ReviewCheckState::Failed,
            Some(format!("timed out after {} s", timeout.as_secs())),
        ),
        Err(err) if err.code == ErrorCode::Unavailable => {
            (ReviewCheckState::NotRun, Some(err.message))
        }
        Err(err) => (ReviewCheckState::Failed, Some(err.message)),
    };
    let found = {
        let orchestration = core.orchestration_state();
        let mut guard = orchestration.lock();
        let Some(run) = guard.checks.get_mut(&entry.session) else {
            return;
        };
        if run.generation != generation {
            return;
        }
        run.state = state;
        run.detail = detail.clone();
        // Finished: nothing left to abort.
        run.task = None;
        let command = run.command.clone();
        let found = run.found;
        let log = if state == ReviewCheckState::Passed {
            Vec::new()
        } else {
            saved_tail(&run.log)
        };
        let slow = timed.then(|| timing(&mut guard.check_times, &entry.project, state, took));
        let saved = Saved {
            check: ReviewCheck {
                state,
                command,
                detail,
                stale: false,
                slow: slow.flatten(),
            },
            tree,
            found,
            log,
        };
        if let Some(e) = guard.reviews.iter_mut().find(|r| r.id == entry.id) {
            e.check = Some(saved);
            orchestration.save(&guard);
        }
        found
    };
    changed(core, entry);
    // A run that lets Ovra keep looks again, as `Saved::lets_keep` reads
    // it: passed, or a found check that could not run here (no sandbox to
    // run it in, or its runner missing).
    if state == ReviewCheckState::Passed || found && state == ReviewCheckState::NotRun {
        super::auto_keep::consider(core, &entry.session);
    }
}

/// Whether a run of `project`'s check that took `took` was slow; a passed
/// run then counts towards the usual time.
fn timing(
    times: &mut std::collections::BTreeMap<ProjectId, Times>,
    project: &ProjectId,
    state: ReviewCheckState,
    took: Duration,
) -> Option<SlowCheck> {
    let times = times.entry(project.clone()).or_default();
    let slow = times.slow(took);
    if state == ReviewCheckState::Passed {
        times.add(took);
    }
    slow
}

/// Saves the item's finished check, or forgets it; whether that changed
/// anything. The caller tells the clients.
fn save(core: &Core, review: &ReviewId, saved: Option<Saved>) -> bool {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    let Some(entry) = state.reviews.iter_mut().find(|r| &r.id == review) else {
        return false;
    };
    if entry.check.is_none() && saved.is_none() {
        return false;
    }
    entry.check = saved;
    orchestration.save(&state);
    true
}

fn changed(core: &Core, entry: &Entry) {
    core.emit(ReviewEvent::Changed {
        project: entry.project.clone(),
        id: entry.id.clone(),
    });
}

/// What `entry`'s item shows of its latest check: a run in progress or one
/// that asks the person, else
/// the saved result, stale when the workspace's look `now` is not the one
/// it judged.
pub(super) async fn view(
    core: &Core,
    entry: &Entry,
    now: Option<&String>,
) -> Option<Box<ReviewCheck>> {
    {
        let state = core.orchestration_state();
        let guard = state.lock();
        if let Some(run) = guard.checks.get(&entry.session).filter(|r| {
            r.review == entry.id && (r.unfinished() || r.state == ReviewCheckState::Asks)
        }) {
            return Some(Box::new(ReviewCheck {
                state: run.state,
                command: run.command.clone(),
                detail: run.detail.clone(),
                stale: false,
                slow: None,
            }));
        }
    }
    let saved = entry.check.as_ref()?;
    let stale = saved.tree.is_some()
        && now.is_some()
        && !judged(core, entry, saved.tree.as_ref(), now).await;
    Some(Box::new(ReviewCheck {
        stale,
        ..saved.check.clone()
    }))
}

/// `review.check_log`: the last lines of the item's check.
pub(super) fn log(
    core: &Core,
    session: &SessionId,
    review: &ReviewId,
) -> Result<Vec<String>, ProtocolError> {
    let state = core.orchestration_state();
    let guard = state.lock();
    if let Some(run) = guard.checks.get(session).filter(|r| &r.review == review) {
        return Ok(run.log.iter().cloned().collect());
    }
    drop(guard);
    match review::find(core, review)?.check {
        // The saved end of a run that did not pass; none for a passed run
        // after a restart. Only the program's own lines: the UI shows them
        // as its output.
        Some(saved) => Ok(saved.log),
        None => Err(super::not_found(format!("a check of review {}", review.0))),
    }
}

/// Kills the worker's check if it has not finished (its review was
/// decided, or the worker ended); a finished result stays.
pub(super) fn forget(core: &Core, session: &SessionId) {
    let state = core.orchestration_state();
    let dropped = {
        let mut guard = state.lock();
        match guard.checks.get(session) {
            Some(run) if run.unfinished() => guard.checks.remove(session),
            _ => None,
        }
    };
    if let Some(run) = dropped {
        tell(core, session, &run);
    }
}

/// A waiting check starts when the agent's turn ends. Once the agent works
/// again after that, an unfinished check judges files that are changing,
/// and goes (a finished one stays, and shows as stale once the files
/// differ); once the agent ends, an unfinished check goes with it. A
/// person's own session's turn that left changes the check has not judged
/// starts one.
pub(super) fn on_status(core: &Core, session: &SessionId, status: &AgentStatus) {
    if status.is_ended() {
        forget(core, session);
        return;
    }
    if *status == AgentStatus::Idle && own(core, session) {
        let core = core.clone();
        let session = session.clone();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move { after_turn(&core, &session).await });
        }
    }
    let state = core.orchestration_state();
    let (launch_now, dropped) = {
        let mut guard = state.lock();
        let Some(run) = guard.checks.get_mut(session) else {
            return;
        };
        match status {
            AgentStatus::Idle => {
                let generation = run.generation;
                (run.pending.take().map(|p| (p, generation)), None)
            }
            AgentStatus::Working | AgentStatus::Starting
                if run.pending.is_none() && run.unfinished() =>
            {
                (None, guard.checks.remove(session))
            }
            _ => (None, None),
        }
    };
    if let Some(((def, entry), generation)) = launch_now {
        // The sandbox or the task's level may have changed since it was asked for.
        if must_ask(core, &entry, &def) {
            if let Some(run) = state.lock().checks.get_mut(session)
                && run.generation == generation
            {
                run.state = ReviewCheckState::Asks;
            }
            changed(core, &entry);
        } else {
            launch(core, &entry, def, generation);
        }
    }
    if let Some(run) = dropped {
        tell(core, session, &run);
    }
}

/// A session the person started themselves: not a worker of a task with a
/// coordinator, which asks for review when its part is done.
fn own(core: &Core, session: &SessionId) -> bool {
    super::tasks::of_worker(core, session).is_none_or(|task| task.solo)
}

/// Runs the check for a person's own session whose turn left changes by the
/// agent that the check has not judged yet.
async fn after_turn(core: &Core, session: &SessionId) {
    let Some(entry) = review::of_session(core, session) else {
        return;
    };
    if entry.state != ReviewState::Open {
        return;
    }
    // Without a check, no diff to read; a broken file shows once asked.
    let Ok(root) = core.root(&entry.project) else {
        return;
    };
    if matches!(read(core.fs_service(), &root).await, Ok(None)) {
        return;
    }
    let busy = {
        let state = core.orchestration_state();
        let guard = state.lock();
        guard.checks.get(session).is_some_and(Run::unfinished)
    };
    if busy {
        return;
    }
    let Ok((files, _, tree)) = review::listed(core, &entry, None).await else {
        return;
    };
    if !files.iter().any(|f| f.by != ChangedBy::Outside) {
        return;
    }
    let judged = entry.check.as_ref().is_some_and(|saved| {
        saved.tree.is_some() && saved.tree == tree && saved.check.state != ReviewCheckState::NotRun
    });
    if !judged {
        start(core, &entry).await;
    }
}

fn tell(core: &Core, session: &SessionId, run: &Run) {
    if let Ok(project) = core.sessions().find(session, |s| s.info().project) {
        core.emit(ReviewEvent::Changed {
            project,
            id: run.review.clone(),
        });
    }
}

/// Collects the run's output while it is the worker's latest.
#[derive(Debug)]
struct Sink {
    core: WeakCore,
    session: SessionId,
    generation: u64,
}

impl SetupSink for Sink {
    fn step(&self, _: usize) {}

    fn output(&self, _: usize, lines: Vec<String>) {
        let Some(core) = self.core.upgrade() else {
            return;
        };
        let state = core.orchestration_state();
        let mut guard = state.lock();
        let Some(run) = guard.checks.get_mut(&self.session) else {
            return;
        };
        if run.generation != self.generation {
            return;
        }
        for line in lines {
            if run.log.len() == MAX_LINES {
                run.log.pop_front();
            }
            run.log.push_back(cut(line));
        }
    }
}

/// The last lines of `log` that fit [`SAVED_LINES`] and [`SAVED_BYTES`],
/// oldest first.
fn saved_tail(log: &VecDeque<String>) -> Vec<String> {
    let mut bytes = 0;
    let mut tail: Vec<String> = log
        .iter()
        .rev()
        .take(SAVED_LINES)
        .take_while(|line| {
            bytes += line.len() + 1;
            bytes <= SAVED_BYTES
        })
        .cloned()
        .collect();
    tail.reverse();
    tail
}

fn cut(mut line: String) -> String {
    if let Some((at, _)) = line.char_indices().nth(MAX_LINE) {
        line.truncate(at);
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_gives_a_command_and_a_timeout() {
        let def = parse(r#"{"command": ["just", "check"], "timeout": 900}"#);
        assert_eq!(
            def,
            Ok(Def {
                command: vec!["just".into(), "check".into()],
                found: false,
                timeout: Duration::from_secs(900),
            })
        );
        let def = parse(r#"{"command": ["npm", "test"]}"#).map(|d| d.timeout);
        assert_eq!(def, Ok(DEFAULT_TIMEOUT));
    }

    #[test]
    fn a_broken_file_says_what_is_wrong() {
        for (text, why) in [
            (r#"{"command": []}"#, "the command is empty"),
            (r#"{"command": [""]}"#, "the program is empty"),
            (r#"{"command": ["a\u0000"]}"#, "NUL byte"),
            (r#"{"command": ["x"], "timeout": 0}"#, "at least 1 second"),
            (r#"{"command": ["x"], "timeout": 3601}"#, "at most 3600"),
            (r#"{"command": ["x"], "shell": true}"#, "unknown field"),
            ("not json", "expected"),
        ] {
            let err = parse(text).err().unwrap_or_default();
            assert!(err.starts_with(FILE) && err.contains(why), "{text}: {err}");
        }
    }

    #[test]
    fn a_run_is_slow_only_far_past_the_usual_time() {
        let secs = Duration::from_secs;
        let mut times = Times::default();
        times.add(secs(40));
        times.add(secs(38));
        // Two runs are not yet a usual time.
        assert_eq!(times.slow(secs(400)), None);
        times.add(secs(300));
        // The median, so one odd run does not move it.
        assert_eq!(times.usual(), Some(secs(40)));
        assert_eq!(times.slow(secs(79)), None);
        let slow = times.slow(secs(120));
        assert_eq!(
            slow,
            Some(SlowCheck {
                took_secs: 120,
                usual_secs: 40
            })
        );
        // Twice a few seconds is still quick.
        let mut quick = Times::default();
        for _ in 0..3 {
            quick.add(secs(5));
        }
        assert_eq!(quick.slow(secs(30)), None);
        for _ in 0..TIMES_KEPT {
            quick.add(secs(60));
        }
        assert_eq!(quick.usual(), Some(secs(60)));
    }

    #[test]
    fn a_saved_tail_keeps_the_last_lines_within_its_limits() {
        let log: VecDeque<String> = (0..SAVED_LINES + 10).map(|i| i.to_string()).collect();
        let tail = saved_tail(&log);
        assert_eq!(tail.len(), SAVED_LINES);
        assert_eq!(tail.last().map(String::as_str), Some("409"));
        assert_eq!(tail.first().map(String::as_str), Some("10"));

        let long: VecDeque<String> = (0..100).map(|i| format!("{i:0>1999}")).collect();
        let tail = saved_tail(&long);
        assert!(tail.iter().map(|l| l.len() + 1).sum::<usize>() <= SAVED_BYTES);
        assert_eq!(tail.len(), SAVED_BYTES / 2000);
        assert_eq!(tail.last(), long.back());
    }

    #[test]
    fn long_lines_are_cut_on_a_character() {
        assert_eq!(cut("é".repeat(MAX_LINE + 5)).chars().count(), MAX_LINE);
        assert_eq!(cut("short".into()), "short");
    }
}
