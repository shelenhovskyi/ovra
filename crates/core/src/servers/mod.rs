//! Managed dev servers (`docs/specs/servers-and-browser.md`, ADR 0008):
//! definitions, states, generations and logs, the pods' netproxies and the
//! loopback grants of the sessions that may reach them. Processes and pods
//! are the [`DevServers`] service's.
//!
//! Lock order: this state's lock may be held while taking the sessions'
//! lock or calling the netproxy, never the other way round. Nothing here
//! calls [`DevServers`] with the lock held: it may report at once.

pub(crate) mod defs;
mod grants;
mod logs;
mod pages;
pub(crate) use pages::page_path;
mod pods;
mod tools;

pub(crate) use logs::strip_ansi;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;

use crate::Core;
use crate::core::WeakCore;
use crate::protocol::agents::{SessionId, SessionMode};
use crate::protocol::audit::AuditEvent;
use crate::protocol::policy::AccessLevel;
use crate::protocol::projects::ProjectId;
use crate::protocol::servers::{
    LogLine, ServerDef, ServerId, ServerInfo, ServerList, ServerStatus, ServersEvent,
    ServersRequest, ServersResponse, StartedBy,
};
use crate::protocol::{ErrorCode, OkResponse, ProtocolError, Response};
use crate::services::{DevServerSpec, DevServers, NetProxy, SandboxStatus, ServerSink};

pub(crate) use grants::{forward, granted_ports, session_started};
pub(crate) use pods::allowlist_changed;

type Result<T> = std::result::Result<T, ProtocolError>;

/// How long a stop waits before SIGKILL, unless the request says.
const DEFAULT_GRACE: Duration = Duration::from_secs(5);
/// How much longer than its grace a restart waits for the old process.
const STOP_SLACK: Duration = Duration::from_secs(5);
/// At most one `servers.output` per server in this time.
const OUTPUT_INTERVAL: Duration = Duration::from_millis(100);
/// Lines one `servers.output` holds; the UI pages older ones from the log.
const MAX_OUTPUT_LINES: usize = 500;

#[derive(Debug)]
pub(crate) struct DevServerState {
    dev: Arc<dyn DevServers>,
    net: Option<Arc<dyn NetProxy>>,
    state: Mutex<State>,
    /// Held by each start, so a pod's netproxy starts once.
    starting: tokio::sync::Mutex<()>,
    /// Bumped on every status change, for those who wait for one.
    changed: watch::Sender<u64>,
    /// The definitions the person saw before a start without a sandbox, by
    /// work dir and name (`unseen`); for this run of Ovra.
    seen: Mutex<BTreeMap<(PathBuf, String), ServerDef>>,
    /// Workers whose clean-up waits for their worktree to go idle.
    waiting: Mutex<std::collections::BTreeSet<SessionId>>,
}

#[derive(Debug, Default)]
struct State {
    servers: Vec<Entry>,
    made: u64,
    pods: BTreeMap<PathBuf, pods::Pod>,
    pods_made: u64,
    /// What each session's netproxy was granted last, by run.
    granted: BTreeMap<SessionId, grants::Given>,
}

/// The main checkout or a worker's worktree: one pod each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) project: ProjectId,
    /// The worker whose worktree it is; `None` for the main checkout.
    pub(crate) session: Option<SessionId>,
    pub(crate) dir: PathBuf,
}

/// A server started at least once; its id, log and generations stay
/// across restarts.
#[derive(Debug)]
struct Entry {
    id: ServerId,
    name: String,
    place: Place,
    status: ServerStatus,
    generation: u64,
    port: u16,
    started_by: StartedBy,
    /// Runs without a sandbox, on the host's loopback (`PodSpec::unsandboxed`).
    unsandboxed: bool,
    log: logs::Log,
    /// Output not yet sent as `servers.output`.
    pending: Vec<LogLine>,
    last_output: Option<Instant>,
    flush_scheduled: bool,
}

impl Entry {
    fn info(&self) -> ServerInfo {
        ServerInfo {
            id: self.id.clone(),
            project: self.place.project.clone(),
            name: self.name.clone(),
            work_dir: self.place.session.clone(),
            status: self.status.clone(),
            generation: self.generation,
            port: self.port,
            started_by: self.started_by.clone(),
            host_url: self
                .unsandboxed
                .then(|| format!("http://localhost:{}/", self.port)),
        }
    }

    fn running(&self) -> bool {
        !ended(&self.status)
    }
}

fn ended(status: &ServerStatus) -> bool {
    matches!(
        status,
        ServerStatus::Exited { .. } | ServerStatus::Failed { .. }
    )
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl DevServerState {
    /// Whether any dev server has not ended.
    pub(crate) fn any_running(&self) -> bool {
        lock(&self.state).servers.iter().any(Entry::running)
    }

    /// The root process of `work_dir`'s pod while one runs.
    pub(crate) fn pod_pid(&self, work_dir: &std::path::Path) -> Option<u32> {
        self.dev.pod_pid(work_dir)
    }

    pub(crate) fn new(dev: Arc<dyn DevServers>, net: Option<Arc<dyn NetProxy>>) -> Self {
        Self {
            dev,
            net,
            state: Mutex::new(State::default()),
            starting: tokio::sync::Mutex::new(()),
            changed: watch::Sender::new(0),
            seen: Mutex::default(),
            waiting: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }
}

pub(crate) async fn handle(core: &Core, request: ServersRequest) -> Result<Response> {
    let answer = match request {
        ServersRequest::List { project, work_dir } => {
            let place = place(core, &project, work_dir.as_ref())?;
            ServersResponse::List(list(core, &place).await)
        }
        ServersRequest::Overview { project } => {
            core.root(&project)?;
            let state = core.dev_servers().lock();
            let servers = state.servers.iter().filter(|e| e.place.project == project);
            ServersResponse::Overview {
                servers: servers.map(Entry::info).collect(),
            }
        }
        ServersRequest::Start {
            project,
            name,
            work_dir,
            confirm,
        } => {
            let place = place(core, &project, work_dir.as_ref())?;
            start(core, place, &name, StartedBy::Person, confirm.as_ref())
                .await?
                .answer()
        }
        ServersRequest::Stop { id, grace_ms } => {
            let grace = grace_ms.map_or(DEFAULT_GRACE, Duration::from_millis);
            stop(core, &id, grace)?;
            return Ok(Response::Ok(OkResponse::Ok));
        }
        ServersRequest::Restart { id, confirm } => {
            restart(core, &id, StartedBy::Person, confirm.as_ref())
                .await?
                .answer()
        }
        ServersRequest::Logs {
            id,
            since,
            limit,
            grep,
        } => {
            let servers = core.dev_servers();
            let state = servers.lock();
            let entry = find(&state, &id)?;
            let page = entry
                .log
                .page(since.unwrap_or(0), limit, grep.as_deref(), false);
            ServersResponse::Logs(page)
        }
        ServersRequest::Page {
            project,
            work_dir,
            path,
        } => {
            let (url, scripts) = pages::page(core, &project, work_dir.as_ref(), &path).await?;
            ServersResponse::Page { url, scripts }
        }
        // A follow-up: the person's forward on the host.
        ServersRequest::Open { .. } => {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "opening servers in a browser is not available in this build",
            ));
        }
    };
    Ok(Response::Servers(answer))
}

/// The work dir a request names: a session's (a worker's worktree, or the
/// main checkout for any other session) or the main checkout.
pub(crate) fn place(
    core: &Core,
    project: &ProjectId,
    session: Option<&SessionId>,
) -> Result<Place> {
    let root = core.root(project)?;
    let main = Place {
        project: project.clone(),
        session: None,
        dir: root,
    };
    let Some(session) = session else {
        return Ok(main);
    };
    let (info, launch) = core.sessions().find(session, |s| (s.info(), s.launch()))?;
    if &info.project != project {
        return Err(not_found(format!("session {}", session.0)));
    }
    if info.mode != SessionMode::Isolated {
        return Ok(main);
    }
    let launch = launch
        .ok_or_else(|| conflict("this worker's worktree is not known since Ovra restarted"))?;
    Ok(Place {
        session: Some(session.clone()),
        dir: launch.cwd,
        ..main
    })
}

async fn list(core: &Core, place: &Place) -> ServerList {
    let (definitions, error) = match defs::of(core, place).await {
        Ok(defs) => (defs, None),
        Err(why) => (Vec::new(), Some(why)),
    };
    let servers = core
        .dev_servers()
        .lock()
        .servers
        .iter()
        .filter(|e| e.place == *place)
        .map(Entry::info)
        .collect();
    ServerList {
        definitions,
        servers,
        error,
    }
}

/// Runs `steps` once, in order, in the pod of the work dir `dir` (the
/// worker `session`'s worktree, or with `None` the main checkout), for a
/// worktree's setup
/// (`docs/specs/worktree-setup.md`): builds the pod's spec, starts its
/// netproxy if no server runs there, calls [`DevServers::setup`], and ends
/// the netproxy afterwards unless a server of that pod runs by then.
/// Whether [`run_steps`] would run steps here without a sandbox, as the
/// person: no sandbox, pods may run without one, not a remote machine.
pub(crate) fn steps_run_bare(core: &Core) -> bool {
    let servers = core.dev_servers();
    matches!(servers.dev.status(), SandboxStatus::Unavailable { .. })
        && servers.dev.runs_unsandboxed()
        && !core.on_remote_machine()
}

/// Where there is no sandbox and pods may run without one, the steps run
/// there as the person's own terminal would: the person's `!` commands,
/// the check before review and a work dir's setup
/// (`docs/specs/auto-level.md`, defaults 1 and 2; owner 2026-12-06).
pub(crate) async fn run_steps(
    core: &Core,
    project: &ProjectId,
    session: Option<&SessionId>,
    dir: PathBuf,
    steps: Vec<crate::services::SetupStep>,
    sink: Arc<dyn crate::services::SetupSink>,
) -> Result<crate::services::SetupEnd> {
    let servers = core.dev_servers();
    let unsandboxed = match servers.dev.status() {
        SandboxStatus::Available { .. } => false,
        SandboxStatus::Unavailable { reason } => {
            if !servers.dev.runs_unsandboxed() || core.on_remote_machine() {
                return Err(ProtocolError::new(ErrorCode::Unavailable, reason));
            }
            true
        }
    };
    let place = Place {
        project: project.clone(),
        session: session.cloned(),
        dir,
    };
    let pod = {
        let _one = servers.starting.lock().await;
        pods::pod(core, &place, &[], unsandboxed).await?
    };
    // Also when the caller drops this future, which kills the step.
    let _end = EndPod {
        core: core.clone(),
        place,
    };
    servers.dev.setup(&pod, steps, sink).await
}

/// Ends the pod's netproxy unless a server of the pod runs, when dropped.
struct EndPod {
    core: Core,
    place: Place,
}

impl Drop for EndPod {
    fn drop(&mut self) {
        let servers = self.core.dev_servers();
        pods::end_pod_if_idle(servers, &mut servers.lock(), &self.place);
    }
}

/// Starts the defined server `name` in `place`, which must not run.
/// What a start did: started the server, or wants the person to see its
/// definition first (`unseen`).
pub(crate) enum Started {
    Server(ServerInfo),
    Confirm(ServerDef),
}

impl Started {
    fn answer(self) -> ServersResponse {
        match self {
            Self::Server(info) => ServersResponse::Server(info),
            Self::Confirm(definition) => ServersResponse::Confirm { definition },
        }
    }

    /// For agents, who are never asked to confirm.
    fn server(self) -> Result<ServerInfo> {
        match self {
            Self::Server(info) => Ok(info),
            Self::Confirm(_) => Err(conflict(
                "this server waits for the person to see its command",
            )),
        }
    }
}

/// Whether the person must see `def` before it runs without a sandbox,
/// where it runs as them: `.ovra/servers.json` is a file agents can write,
/// so a definition the person did not see yet, or one changed since, is
/// shown once (`confirm` is what they saw). Agents at Full access run as
/// the person already and are not asked.
fn unseen(
    core: &Core,
    place: &Place,
    def: &ServerDef,
    by: &StartedBy,
    confirm: Option<&ServerDef>,
) -> Option<ServerDef> {
    if *by != StartedBy::Person {
        return None;
    }
    let mut seen = lock(&core.dev_servers().seen);
    let key = (place.dir.clone(), def.name.clone());
    if seen.get(&key) == Some(def) {
        return None;
    }
    if confirm == Some(def) {
        seen.insert(key, def.clone());
        return None;
    }
    Some(def.clone())
}

async fn start(
    core: &Core,
    place: Place,
    name: &str,
    by: StartedBy,
    confirm: Option<&ServerDef>,
) -> Result<Started> {
    let servers = core.dev_servers();
    let unsandboxed = match servers.dev.status() {
        SandboxStatus::Available { .. } => false,
        SandboxStatus::Unavailable { reason } => {
            unsandboxed_start(core, &by, reason)?;
            true
        }
    };
    if let Some(worker) = &place.session {
        let ended = core.sessions().find(worker, |s| s.status().is_ended());
        if ended == Ok(true) {
            return Err(conflict(
                "this worker has ended: its worktree's servers stay stopped",
            ));
        }
    }
    let _one = servers.starting.lock().await;
    let defs = defs::of(core, &place)
        .await
        .map_err(|why| ProtocolError::new(ErrorCode::BadRequest, why))?;
    let def = defs
        .iter()
        .find(|d| d.name == name)
        .ok_or_else(|| not_found(format!("server {name} in {}", defs::FILE)))?;
    if unsandboxed && let Some(def) = unseen(core, &place, def, &by, confirm) {
        return Ok(Started::Confirm(def));
    }
    // The pod's last server may end while its netproxy starts.
    let mut tries = 0;
    let (pod, spec) = loop {
        let pod = pods::pod(core, &place, &defs, unsandboxed).await?;
        match register(core, &place, def, &by, unsandboxed) {
            Ok(Some(spec)) => break (pod, spec),
            Ok(None) => {}
            Err(err) => {
                pods::end_pod_if_idle(servers, &mut servers.lock(), &place);
                return Err(err);
            }
        }
        tries += 1;
        if tries == 3 {
            return Err(conflict("the server's pod kept ending while it started"));
        }
    };
    let sink: Arc<dyn ServerSink> = Arc::new(Sink(core.downgrade()));
    let (id, generation) = (spec.id.clone(), spec.generation);
    match servers.dev.start(&pod, spec, sink) {
        Ok(()) => {
            let event = AuditEvent::ServerStarted {
                server: id.clone(),
                name: name.to_owned(),
                generation,
                by,
            };
            crate::audit::record(core, &place.project, place.session.as_ref(), event);
        }
        Err(err) => {
            let failed = ServerStatus::Failed {
                reason: err.message,
            };
            report(core, &id, generation, failed, false);
        }
    }
    let state = servers.lock();
    find(&state, &id).map(Entry::info).map(Started::Server)
}

/// Whether `by` may start a server without a sandbox, on a system that has
/// none (macOS for now; owner 2026-12-03): the person may, as from their
/// own terminal, and an agent only at Full access or Bypass, which runs its commands
/// as the person already.
fn unsandboxed_start(core: &Core, by: &StartedBy, reason: String) -> Result<()> {
    // On a remote machine `localhost` would name the wrong computer.
    if !core.dev_servers().dev.runs_unsandboxed() || core.on_remote_machine() {
        return Err(ProtocolError::new(ErrorCode::Unavailable, reason));
    }
    let StartedBy::Agent { session } = by else {
        return Ok(());
    };
    let access = core.sessions().find(session, |s| s.info().access)?;
    if access.is_some_and(AccessLevel::outside_sandbox) {
        return Ok(());
    }
    Err(ProtocolError::new(
        ErrorCode::Unavailable,
        "there is no sandbox here: the person starts this server, or gives the task Full access",
    ))
}

/// Makes the next generation of `def` in `place` `starting`; `None` when
/// the pod went away meanwhile.
fn register(
    core: &Core,
    place: &Place,
    def: &crate::protocol::servers::ServerDef,
    by: &StartedBy,
    unsandboxed: bool,
) -> Result<Option<DevServerSpec>> {
    let mut state = core.dev_servers().lock();
    if !state.pods.contains_key(&place.dir) {
        return Ok(None);
    }
    let at = state
        .servers
        .iter()
        .position(|e| e.place == *place && e.name == def.name);
    let at = match at {
        Some(at) if state.servers[at].running() => {
            return Err(conflict(format!("server {} already runs", def.name)));
        }
        Some(at) => at,
        None => {
            state.made += 1;
            let id = ServerId(format!("srv{}", state.made));
            state.servers.push(Entry {
                id,
                name: def.name.clone(),
                place: place.clone(),
                status: ServerStatus::Starting,
                generation: 0,
                port: def.port,
                started_by: by.clone(),
                unsandboxed,
                log: logs::Log::default(),
                pending: Vec::new(),
                last_output: None,
                flush_scheduled: false,
            });
            state.servers.len() - 1
        }
    };
    let entry = &mut state.servers[at];
    entry.generation += 1;
    entry.status = ServerStatus::Starting;
    entry.port = def.port;
    entry.started_by = by.clone();
    entry.unsandboxed = unsandboxed;
    core.logs().add(
        crate::logs::NewSource {
            project: place.project.clone(),
            session: place.session.clone(),
            kind: crate::protocol::logs::LogSourceKind::Server,
            key: entry.id.0.clone(),
            label: entry.name.clone(),
        },
        None,
    );
    let spec = DevServerSpec {
        id: entry.id.clone(),
        generation: entry.generation,
        line: defs::command_line(def, &place.dir),
        port: def.port,
        ready: def.ready.clone(),
    };
    emit_status(core, entry);
    Ok(Some(spec))
}

/// Asks a running server to end; its end is reported later.
fn stop(core: &Core, id: &ServerId, grace: Duration) -> Result<()> {
    let servers = core.dev_servers();
    {
        let mut state = servers.lock();
        let entry = find_mut(&mut state, id)?;
        if !matches!(entry.status, ServerStatus::Starting | ServerStatus::Ready) {
            return Ok(());
        }
        entry.status = ServerStatus::Stopping;
        emit_status(core, entry);
        let place = entry.place.clone();
        grants::regrant(core, &mut state, &place);
    }
    servers.changed.send_modify(|n| *n += 1);
    servers.dev.stop(id, grace);
    Ok(())
}

/// A session's `run` ended: its grants go, and so do the servers of its
/// worktree if it is a worker. Those of the main checkout belong to nobody.
pub(crate) fn session_ended(core: &Core, session: &SessionId, run: u64) {
    grants::session_ended(core, session, run);
    // Unless a resume started the next run meanwhile.
    let ended = core
        .sessions()
        .find(session, |s| s.run() == run && s.status().is_ended());
    if ended == Ok(true) {
        stop_worktree(core, session);
        crate::tunnels::session_ended(core, session);
        crate::desktop::session_ended(core, session);
    }
}

/// Asks every running server in the worktree of the worker `session` to
/// end; returns their ids.
fn stop_worktree(core: &Core, session: &SessionId) -> Vec<ServerId> {
    let ids: Vec<ServerId> = core
        .dev_servers()
        .lock()
        .servers
        .iter()
        .filter(|e| e.place.session.as_ref() == Some(session) && e.running())
        .map(|e| e.id.clone())
        .collect();
    for id in &ids {
        let _ = stop(core, id, DEFAULT_GRACE);
    }
    ids
}

/// Ends the servers of a worker's worktree, then waits for its pod to end,
/// before its changes are applied or the worktree goes, so nothing writes
/// or holds it meanwhile. False if a server or the pod still runs then.
pub(crate) async fn worktree_stopped(core: &Core, session: &SessionId) -> bool {
    for id in stop_worktree(core, session) {
        let limit = DEFAULT_GRACE + STOP_SLACK;
        match wait(core, &id, limit, |e| !e.running()).await {
            Ok(info) if !ended(&info.status) => return false,
            _ => {}
        }
    }
    let servers = core.dev_servers();
    for dir in worktree_dirs(core, session).1 {
        let ended = servers.dev.pod_ended(dir);
        if tokio::time::timeout(STOP_SLACK, ended).await.is_err() {
            return false;
        }
    }
    true
}

/// Whether the work dirs of the worker `session` ever had servers, any
/// still runs, and those dirs.
fn worktree_dirs(core: &Core, session: &SessionId) -> (bool, Vec<PathBuf>) {
    let state = core.dev_servers().lock();
    let mine = state
        .servers
        .iter()
        .filter(|e| e.place.session.as_ref() == Some(session));
    let running = mine.clone().any(Entry::running);
    let dirs: std::collections::BTreeSet<PathBuf> = mine.map(|e| e.place.dir.clone()).collect();
    (running, dirs.into_iter().collect())
}

/// Whether nothing runs in the worker's worktree, its pods' processes
/// included; checked without waiting, for those that must not block.
pub(crate) async fn worktree_idle(core: &Core, session: &SessionId) -> bool {
    let (running, dirs) = worktree_dirs(core, session);
    if running {
        return false;
    }
    let dev = &core.dev_servers().dev;
    let ended = async {
        for dir in dirs {
            dev.pod_ended(dir).await;
        }
    };
    // A timeout polls its future once before its clock.
    tokio::time::timeout(Duration::ZERO, ended).await.is_ok()
}

/// Resolves once the worker's worktree is idle: its servers stopped and
/// its pods' processes ended, however long that takes. `None` when
/// another caller already waits for it. Holds the core only weakly.
pub(crate) fn when_idle(
    core: &Core,
    session: &SessionId,
) -> Option<impl std::future::Future<Output = ()> + Send + 'static> {
    let servers = core.dev_servers();
    if !lock(&servers.waiting).insert(session.clone()) {
        return None;
    }
    let (weak, session) = (core.downgrade(), session.clone());
    Some(async move {
        let dirs = match weak.upgrade() {
            Some(core) => {
                worktree_stopped(&core, &session).await;
                worktree_dirs(&core, &session).1
            }
            None => return,
        };
        let dev = weak.upgrade().map(|core| core.dev_servers().dev.clone());
        if let Some(dev) = dev {
            for dir in dirs {
                dev.pod_ended(dir).await;
            }
        }
        if let Some(core) = weak.upgrade() {
            lock(&core.dev_servers().waiting).remove(&session);
        }
    })
}

/// Stop, wait for the end, then start with a new generation.
async fn restart(
    core: &Core,
    id: &ServerId,
    by: StartedBy,
    confirm: Option<&ServerDef>,
) -> Result<Started> {
    let (place, name) = {
        let state = core.dev_servers().lock();
        let entry = find(&state, id)?;
        (entry.place.clone(), entry.name.clone())
    };
    // A definition the person did not see yet keeps the running one running
    // (`start` checks again, so a file changed after this still waits).
    if let SandboxStatus::Unavailable { reason } = core.dev_servers().dev.status() {
        // Refused at once where it may not run without one: nothing to show.
        unsandboxed_start(core, &by, reason)?;
        let defs = defs::of(core, &place)
            .await
            .map_err(|why| ProtocolError::new(ErrorCode::BadRequest, why))?;
        if let Some(def) = defs.iter().find(|d| d.name == name)
            && let Some(def) = unseen(core, &place, def, &by, confirm)
        {
            return Ok(Started::Confirm(def));
        }
    }
    stop(core, id, DEFAULT_GRACE)?;
    let stopped = wait(core, id, DEFAULT_GRACE + STOP_SLACK, |e| !e.running()).await?;
    if stopped.status == ServerStatus::Stopping {
        return Err(conflict(format!("server {name} did not stop")));
    }
    start(core, place, &name, by, confirm).await
}

/// Waits until `done` holds for the server, or `limit` passed; returns
/// it as it is then.
async fn wait(
    core: &Core,
    id: &ServerId,
    limit: Duration,
    done: impl Fn(&Entry) -> bool,
) -> Result<ServerInfo> {
    let servers = core.dev_servers();
    let mut changed = servers.changed.subscribe();
    let check = || {
        let state = servers.lock();
        find(&state, id).map(|e| (done(e), e.info()))
    };
    let waiting = async {
        loop {
            let (done, info) = check()?;
            if done || changed.changed().await.is_err() {
                return Ok(info);
            }
        }
    };
    match tokio::time::timeout(limit, waiting).await {
        Ok(result) => result,
        Err(_) => check().map(|(_, info)| info),
    }
}

/// Reports to the core; holds it weakly, as the service outlives nothing.
#[derive(Debug)]
struct Sink(WeakCore);

impl ServerSink for Sink {
    fn output(&self, id: &ServerId, generation: u64, lines: Vec<String>) {
        if let Some(core) = self.0.upgrade() {
            output(&core, id, generation, lines);
        }
    }

    fn status(&self, id: &ServerId, generation: u64, status: ServerStatus) {
        if let Some(core) = self.0.upgrade() {
            report(&core, id, generation, status, true);
        }
    }
}

fn output(core: &Core, id: &ServerId, generation: u64, lines: Vec<String>) {
    let mut state = core.dev_servers().lock();
    let Some(entry) = state
        .servers
        .iter_mut()
        .find(|e| &e.id == id && e.generation == generation)
    else {
        return;
    };
    let source = log_source(id);
    for text in lines {
        core.logs().push(&source, None, &text);
        let line = entry.log.push(text);
        entry.pending.push(line);
    }
    let over = entry.pending.len().saturating_sub(MAX_OUTPUT_LINES);
    entry.pending.drain(..over);
    if entry.flush_scheduled {
        return;
    }
    let due = entry.last_output.map(|t| t + OUTPUT_INTERVAL);
    match (due, tokio::runtime::Handle::try_current()) {
        (Some(due), Ok(runtime)) if due > Instant::now() => {
            entry.flush_scheduled = true;
            let (core, id) = (core.downgrade(), id.clone());
            runtime.spawn(async move {
                tokio::time::sleep_until(due).await;
                if let Some(core) = core.upgrade() {
                    let mut state = core.dev_servers().lock();
                    if let Some(entry) = state.servers.iter_mut().find(|e| e.id == id) {
                        entry.flush_scheduled = false;
                        flush(&core, entry);
                    }
                }
            });
        }
        _ => flush(core, entry),
    }
}

/// Sends the pending output as one `servers.output`.
fn flush(core: &Core, entry: &mut Entry) {
    if entry.pending.is_empty() {
        return;
    }
    entry.last_output = Some(Instant::now());
    core.emit(ServersEvent::Output {
        id: entry.id.clone(),
        lines: std::mem::take(&mut entry.pending),
    });
}

/// A status the service reported for `generation`, or a failed start
/// (`started` false: no `ServerStopped`, as no `ServerStarted` came).
fn report(core: &Core, id: &ServerId, generation: u64, status: ServerStatus, started: bool) {
    let servers = core.dev_servers();
    {
        let mut state = servers.lock();
        let Some(entry) = state
            .servers
            .iter_mut()
            .find(|e| &e.id == id && e.generation == generation)
        else {
            return;
        };
        let allowed = match &status {
            ServerStatus::Ready => entry.status == ServerStatus::Starting,
            s if ended(s) => entry.running(),
            _ => false,
        };
        if !allowed {
            return;
        }
        flush(core, entry);
        if ended(&status) {
            let source = log_source(id);
            let said = match &status {
                ServerStatus::Failed { reason } => Some(format!("Failed: {reason}")),
                ServerStatus::Exited { code: Some(code) } if *code != 0 => {
                    Some(format!("Exited with code {code}"))
                }
                _ => None,
            };
            if let Some(said) = said {
                core.logs()
                    .push(&source, Some(crate::protocol::logs::LogLevel::Error), &said);
            }
            core.logs().end(&source);
        }
        entry.status = status.clone();
        emit_status(core, entry);
        let place = entry.place.clone();
        if started && ended(&status) {
            let code = match status {
                ServerStatus::Exited { code } => code,
                _ => None,
            };
            let event = AuditEvent::ServerStopped {
                server: id.clone(),
                name: entry.name.clone(),
                generation,
                code,
            };
            crate::audit::record(core, &place.project, place.session.as_ref(), event);
        }
        grants::regrant(core, &mut state, &place);
        if ended(&status) {
            pods::end_pod_if_idle(servers, &mut state, &place);
        }
    }
    servers.changed.send_modify(|n| *n += 1);
}

/// Server `id`'s source in the task's log.
fn log_source(id: &ServerId) -> String {
    format!("server:{}", id.0)
}

fn emit_status(core: &Core, entry: &Entry) {
    core.emit(ServersEvent::Status {
        id: entry.id.clone(),
        project: entry.place.project.clone(),
        status: entry.status.clone(),
        generation: entry.generation,
    });
}

/// The server `id` as it is now, if Ovra still knows it.
pub(crate) fn current(core: &Core, id: &ServerId) -> Option<ServerInfo> {
    let state = core.dev_servers().lock();
    find(&state, id).ok().map(Entry::info)
}

/// Bumped on every status change of any server.
pub(crate) fn changes(core: &Core) -> watch::Receiver<u64> {
    core.dev_servers().changed.subscribe()
}

fn find<'a>(state: &'a State, id: &ServerId) -> Result<&'a Entry> {
    state
        .servers
        .iter()
        .find(|e| &e.id == id)
        .ok_or_else(|| not_found(format!("server {}", id.0)))
}

fn find_mut<'a>(state: &'a mut State, id: &ServerId) -> Result<&'a mut Entry> {
    state
        .servers
        .iter_mut()
        .find(|e| &e.id == id)
        .ok_or_else(|| not_found(format!("server {}", id.0)))
}

fn not_found(what: impl std::fmt::Display) -> ProtocolError {
    ProtocolError::new(ErrorCode::NotFound, format!("{what} not found"))
}

fn conflict(message: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::Conflict, message)
}

#[cfg(test)]
mod tests;
