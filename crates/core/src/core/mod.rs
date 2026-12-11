use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::broadcast;

use crate::agents::{self, Sessions};
use crate::cloning::Clones;
use crate::orchestration::{self, Orchestration};
use crate::path::RelPath;
use crate::protocol::agents::{AgentsEvent, AgentsRequest, SessionId};
use crate::protocol::audit::{AuditEvent, DecidedBy};
use crate::protocol::fs::{
    DirListing, EntryKind, FilePart, FsRequest, FsResponse, MAX_FILES_PAGE, MAX_PART, part_mime,
};
use crate::protocol::info::{CoreInfo, InfoEvent, InfoRequest, InfoResponse};
use crate::protocol::open::OpenRequest;
use crate::protocol::permissions::PermissionsRequest;
use crate::protocol::policy::AccessLevel;
use crate::protocol::projects::{
    EditorGroup, ProjectId, ProjectStatePatch, ProjectsEvent, ProjectsRequest, ProjectsResponse,
    Shown,
};
use crate::protocol::terminals::{TerminalsRequest, TerminalsResponse};
use crate::protocol::{ErrorCode, Event, OkResponse, ProtocolError, Request, Response};
use crate::search::{self, Searches};
use crate::servers::DevServerState;
use crate::services::{
    AgentRuntime, AuditLog, Browser, CommandLine, Databases, DevServers, EventSink, Extensions,
    Forge, FsService, GitService, IdeTools, KeepAwake, LanguageServers, LongRuns, NetProxy, Opener,
    ProjectStore, RemoteAccess, RemoteHosts, ResourceMonitor, Sandbox, SandboxStatus, Secrets,
    SessionStore, Simulators, TerminalService, Unavailable, Worktrees,
};

const EVENT_CAPACITY: usize = 1024;

/// Wires services into a [`Core`]. Services left out answer `unavailable`.
#[derive(Debug)]
pub struct CoreBuilder {
    mode: String,
    projects: Arc<dyn ProjectStore>,
    fs: Arc<dyn FsService>,
    opener: Arc<dyn Opener>,
    terminals: Arc<dyn TerminalService>,
    agents: Arc<dyn AgentRuntime>,
    sessions: Arc<dyn SessionStore>,
    worktrees: Arc<dyn Worktrees>,
    worktrees_dir: Option<PathBuf>,
    data_dir: Option<PathBuf>,
    git: Arc<dyn GitService>,
    ide_tools: Arc<dyn IdeTools>,
    secrets: Arc<dyn Secrets>,
    audit: Arc<dyn AuditLog>,
    netproxy: Option<Arc<dyn NetProxy>>,
    lsp: Arc<dyn LanguageServers>,
    dev_servers: Arc<dyn DevServers>,
    browser: Arc<dyn Browser>,
    forge: Arc<dyn Forge>,
    resources: Option<Arc<dyn ResourceMonitor>>,
    keep_awake: Arc<dyn KeepAwake>,
    on_device: Arc<dyn crate::services::OnDevice>,
    power_source: Option<Arc<dyn crate::services::PowerSource>>,
    pinned: Arc<dyn crate::services::PinnedFiles>,
    backups: Option<Arc<dyn crate::services::Backups>>,
    crash_reports: Option<Arc<dyn crate::services::CrashReports>>,
    updates: Option<Arc<dyn crate::services::Updates>>,
    extensions: Arc<dyn Extensions>,
    simulators: Arc<dyn Simulators>,
    databases: Arc<dyn Databases>,
    code: Arc<dyn crate::services::CodeRunner>,
    tunnels: Arc<dyn crate::services::Tunnels>,
    app_pages: Arc<dyn crate::services::AppPages>,
    desktop: Arc<dyn crate::services::DesktopApps>,
    remote: Arc<dyn RemoteAccess>,
    ssh: Arc<dyn RemoteHosts>,
    sandbox: Option<Arc<dyn Sandbox>>,
    long_runs: Arc<dyn LongRuns>,
    attachments: Arc<dyn crate::services::Attachments>,
    containers: Arc<dyn crate::services::Containers>,
    debuggers: Arc<dyn crate::services::Debuggers>,
}

impl CoreBuilder {
    pub fn projects(mut self, store: Arc<dyn ProjectStore>) -> Self {
        self.projects = store;
        self
    }

    pub fn fs(mut self, fs: Arc<dyn FsService>) -> Self {
        self.fs = fs;
        self
    }

    pub fn opener(mut self, opener: Arc<dyn Opener>) -> Self {
        self.opener = opener;
        self
    }

    pub fn terminals(mut self, terminals: Arc<dyn TerminalService>) -> Self {
        self.terminals = terminals;
        self
    }

    pub fn agents(mut self, runtime: Arc<dyn AgentRuntime>) -> Self {
        self.agents = runtime;
        self
    }

    /// Where agent sessions are kept across restarts; without one they last
    /// for this run only.
    pub fn sessions(mut self, store: Arc<dyn SessionStore>) -> Self {
        self.sessions = store;
        self
    }

    pub fn worktrees(mut self, worktrees: Arc<dyn Worktrees>) -> Self {
        self.worktrees = worktrees;
        self
    }

    /// Where workers' worktrees go: a folder in Ovra's data directory,
    /// outside every repository. Without one, coordinators cannot start
    /// workers.
    pub fn worktrees_dir(mut self, dir: PathBuf) -> Self {
        self.worktrees_dir = Some(dir);
        self
    }

    /// Ovra's own data directory: the project list, rules, sessions and
    /// workers' copies. Full access still asks before an agent touches it
    /// outside its own copy (ADR 0019).
    pub fn data_dir(mut self, dir: PathBuf) -> Self {
        self.data_dir = Some(dir);
        self
    }

    pub fn git(mut self, git: Arc<dyn GitService>) -> Self {
        self.git = git;
        self
    }

    pub fn ide_tools(mut self, tools: Arc<dyn IdeTools>) -> Self {
        self.ide_tools = tools;
        self
    }

    /// Where secrets' values are kept: the OS keychain.
    pub fn secrets(mut self, secrets: Arc<dyn Secrets>) -> Self {
        self.secrets = secrets;
        self
    }

    /// Where the audit log is kept; without one nothing is recorded and
    /// `audit.list` answers `unavailable`.
    pub fn audit(mut self, log: Arc<dyn AuditLog>) -> Self {
        self.audit = log;
        self
    }

    /// Proxies sessions' network through per-session netproxies. Without
    /// one, sessions' network is open (`docs/specs/security.md`).
    pub fn netproxy(mut self, netproxy: Arc<dyn NetProxy>) -> Self {
        self.netproxy = Some(netproxy);
        self
    }

    /// Language servers for trusted projects (ADR 0007).
    pub fn lsp(mut self, servers: Arc<dyn LanguageServers>) -> Self {
        self.lsp = servers;
        self
    }

    /// Runs the projects' dev servers in sandbox pods (ADR 0008).
    pub fn dev_servers(mut self, servers: Arc<dyn DevServers>) -> Self {
        self.dev_servers = servers;
        self
    }

    /// A browser per agent session, behind the session's netproxy (ADR 0009).
    pub fn browser(mut self, browser: Arc<dyn Browser>) -> Self {
        self.browser = browser;
        self
    }

    /// Pushes and pull requests through the person's `gh` (ADR 0010).
    pub fn forge(mut self, forge: Arc<dyn Forge>) -> Self {
        self.forge = forge;
        self
    }

    /// Measures agents' memory and CPU and holds queued workers back while
    /// the computer is short of either (`docs/specs/agent-resources.md`).
    pub fn resources(mut self, monitor: Arc<dyn ResourceMonitor>) -> Self {
        self.resources = Some(monitor);
        self
    }

    /// Keeps the computer awake while agents work (`power.*`).
    pub fn keep_awake(mut self, keep_awake: Arc<dyn KeepAwake>) -> Self {
        self.keep_awake = keep_awake;
        self
    }

    /// Dictation and a small model on the computer itself (`ondevice.*`).
    pub fn on_device(mut self, on_device: Arc<dyn crate::services::OnDevice>) -> Self {
        self.on_device = on_device;
        self
    }

    /// Tells when the computer runs on battery, for "On battery: at most
    /// N agents at once" (`docs/specs/computer-limits.md`).
    pub fn power_source(mut self, source: Arc<dyn crate::services::PowerSource>) -> Self {
        self.power_source = Some(source);
        self
    }

    /// Fetches language grammars on first use (`grammars.get`).
    pub fn pinned_files(mut self, pinned: Arc<dyn crate::services::PinnedFiles>) -> Self {
        self.pinned = pinned;
        self
    }

    /// Ovra's own updates (`update.*`, ADR 0043); only release builds
    /// have them.
    pub fn updates(mut self, updates: Arc<dyn crate::services::Updates>) -> Self {
        self.updates = Some(updates);
        self
    }

    /// Makes quiet daily copies of the database (`info.backups`).
    pub fn backups(mut self, backups: Arc<dyn crate::services::Backups>) -> Self {
        self.backups = Some(backups);
        self
    }

    /// Crash report files and safe start (`info.crash`).
    pub fn crash_reports(mut self, reports: Arc<dyn crate::services::CrashReports>) -> Self {
        self.crash_reports = Some(reports);
        self
    }

    /// Extensions the person added (`ext.*`, ADR 0031).
    pub fn extensions(mut self, extensions: Arc<dyn Extensions>) -> Self {
        self.extensions = extensions;
        self
    }

    /// The iOS Simulator in the side panel (ADR 0023).
    pub fn simulators(mut self, simulators: Arc<dyn Simulators>) -> Self {
        self.simulators = simulators;
        self
    }

    /// Desktop apps agents launch (`docs/specs/desktop-apps.md`).
    pub fn desktop(mut self, desktop: Arc<dyn crate::services::DesktopApps>) -> Self {
        self.desktop = desktop;
        self
    }

    /// Tool servers' screens on loopback (`docs/specs/mcp-apps.md`).
    pub fn app_pages(mut self, pages: Arc<dyn crate::services::AppPages>) -> Self {
        self.app_pages = pages;
        self
    }

    /// Public links to dev servers (`docs/specs/tunnels.md`).
    pub fn tunnels(mut self, tunnels: Arc<dyn crate::services::Tunnels>) -> Self {
        self.tunnels = tunnels;
        self
    }

    /// The work dir's databases (`docs/specs/databases.md`).
    pub fn databases(mut self, databases: Arc<dyn Databases>) -> Self {
        self.databases = databases;
        self
    }

    /// Agents' scripts (`docs/specs/code-mode.md`).
    pub fn code(mut self, code: Arc<dyn crate::services::CodeRunner>) -> Self {
        self.code = code;
        self
    }

    /// Agents' long runs (`docs/specs/long-runs.md`).
    pub fn long_runs(mut self, long_runs: Arc<dyn LongRuns>) -> Self {
        self.long_runs = long_runs;
        self
    }

    /// Where pasted and dropped files are kept (`docs/specs/attachments.md`).
    pub fn attachments(mut self, attachments: Arc<dyn crate::services::Attachments>) -> Self {
        self.attachments = attachments;
        self
    }

    /// The projects' compose containers, read for their logs.
    pub fn containers(mut self, containers: Arc<dyn crate::services::Containers>) -> Self {
        self.containers = containers;
        self
    }

    /// Debug adapters for agents' `debug_*` tools (`docs/specs/debugger.md`).
    pub fn debuggers(mut self, debuggers: Arc<dyn crate::services::Debuggers>) -> Self {
        self.debuggers = debuggers;
        self
    }

    /// Phone access over the LAN (ADR 0014).
    pub fn remote(mut self, remote: Arc<dyn RemoteAccess>) -> Self {
        self.remote = remote;
        self
    }

    /// Remote machines over the person's own SSH (ADR 0016).
    pub fn ssh(mut self, ssh: Arc<dyn RemoteHosts>) -> Self {
        self.ssh = ssh;
        self
    }

    /// The sandbox agents run in, for `setup.check` only: the runtimes
    /// get their own.
    pub fn sandbox(mut self, sandbox: Arc<dyn Sandbox>) -> Self {
        self.sandbox = Some(sandbox);
        self
    }

    pub fn build(self) -> Core {
        let (events, _) = broadcast::channel(EVENT_CAPACITY);
        let kept = self.sessions.clone();
        let runtime = self.agents.clone();
        let netproxy = self.netproxy.clone();
        let updates = crate::update::State::new(self.updates, self.data_dir.clone());
        let core = Core {
            inner: Arc::new(Inner {
                mode: self.mode,
                data_dir: self.data_dir,
                projects: self.projects,
                fs: self.fs,
                opener: self.opener,
                terminals: self.terminals,
                agents: self.agents,
                dev_servers: DevServerState::new(self.dev_servers, self.netproxy.clone()),
                browser: crate::browser::BrowserState::new(self.browser),
                forge: self.forge,
                resources: crate::resources::Resources::new(self.resources),
                sessions: Arc::new(Sessions::new(
                    self.sessions,
                    self.worktrees.clone(),
                    self.netproxy,
                    runtime.clone(),
                )),
                worktrees: self.worktrees,
                git: self.git,
                orchestration: Orchestration::new(self.worktrees_dir, kept),
                held: Mutex::new(None),
                open: Mutex::new(BTreeMap::new()),
                shown: Mutex::new(None),
                groups_lock: Mutex::new(()),
                searches: Searches::default(),
                clones: Clones::default(),
                secrets: self.secrets,
                changing_secrets: tokio::sync::Mutex::new(()),
                syncing: Mutex::new(BTreeMap::new()),
                audit: self.audit,
                lsp: self.lsp,
                lsp_servers: crate::lsp::Servers::default(),
                audit_state: crate::audit::State::default(),
                power: crate::power::State::new(self.keep_awake),
                on_device: self.on_device,
                updates,
                battery: crate::computer::battery::Battery::new(self.power_source),
                backups: crate::backup::State::new(self.backups),
                crash: crate::crash::State::new(self.crash_reports),
                pinned: self.pinned,
                ext: crate::ext::handle::State::new(self.extensions, netproxy),
                simulators: self.simulators,
                simulator: crate::simulator::State::default(),
                places: crate::places::Places::default(),
                databases: self.databases,
                db: crate::db::State::default(),
                code: self.code,
                tunnels: self.tunnels,
                tunnel_state: crate::tunnels::State::default(),
                app_pages: self.app_pages,
                apps: crate::apps::State::default(),
                desktop: self.desktop,
                desktop_state: crate::desktop::State::default(),
                remote: self.remote,
                ssh: self.ssh,
                sandbox: self.sandbox,
                long_runs: self.long_runs,
                attachments: self.attachments,
                attachments_tidied: std::sync::Mutex::new(None),
                containers: self.containers,
                debuggers: self.debuggers,
                long_run: crate::agents::long_runs::State::default(),
                term_tools: crate::agents::term_tools::State::default(),
                profiles: crate::agents::profile::Kept::default(),
                debug: crate::agents::debug::State::default(),
                logs: crate::logs::Logs::default(),
                net: crate::net::Net::default(),
                schedules: crate::schedules::State::default(),
                shell: crate::shell::State::default(),
            }),
            events,
        };
        core.inner
            .sessions
            .link_ide(self.ide_tools, core.downgrade());
        orchestration::restore(&core);
        crate::schedules::start_clock(&core);
        crate::computer::battery::start(&core);
        crate::backup::tick(&core, agents::now_ms(), false);
        core
    }
}

/// The Ovra core. Cheap to clone; clones share state.
#[derive(Debug, Clone)]
pub struct Core {
    inner: Arc<Inner>,
    events: broadcast::Sender<Event>,
}

#[derive(Debug)]
struct Inner {
    mode: String,
    data_dir: Option<PathBuf>,
    projects: Arc<dyn ProjectStore>,
    fs: Arc<dyn FsService>,
    opener: Arc<dyn Opener>,
    terminals: Arc<dyn TerminalService>,
    agents: Arc<dyn AgentRuntime>,
    worktrees: Arc<dyn Worktrees>,
    git: Arc<dyn GitService>,
    orchestration: Orchestration,
    sessions: Arc<Sessions>,
    /// The project held by requests sent through [`Core::handle`] directly.
    held: Mutex<Option<ProjectId>>,
    /// Open projects and how many clients hold each; each is watched.
    open: Mutex<BTreeMap<ProjectId, usize>>,
    /// What the window last said it shows (`projects.set_shown`), for phones.
    shown: Mutex<Option<Shown>>,
    /// Changes to the groups of projects, one at a time (ADR 0038).
    groups_lock: Mutex<()>,
    searches: Searches,
    clones: Clones,
    secrets: Arc<dyn Secrets>,
    /// Held while secrets or the projects they belong to change, so a
    /// check and the change it guards see the same state.
    changing_secrets: tokio::sync::Mutex<()>,
    /// One per project, held while a fetch, pull or push talks to the
    /// remote and records where its branch is, so a slow fetch does not
    /// record an older commit over a push that ended meanwhile.
    syncing: Mutex<BTreeMap<ProjectId, Arc<tokio::sync::Mutex<()>>>>,
    audit: Arc<dyn AuditLog>,
    lsp: Arc<dyn LanguageServers>,
    lsp_servers: crate::lsp::Servers,
    audit_state: crate::audit::State,
    dev_servers: DevServerState,
    browser: crate::browser::BrowserState,
    forge: Arc<dyn Forge>,
    resources: crate::resources::Resources,
    power: crate::power::State,
    on_device: Arc<dyn crate::services::OnDevice>,
    updates: crate::update::State,
    battery: crate::computer::battery::Battery,
    backups: crate::backup::State,
    crash: crate::crash::State,
    pinned: Arc<dyn crate::services::PinnedFiles>,
    ext: crate::ext::handle::State,
    simulators: Arc<dyn Simulators>,
    simulator: crate::simulator::State,
    places: crate::places::Places,
    databases: Arc<dyn Databases>,
    db: crate::db::State,
    code: Arc<dyn crate::services::CodeRunner>,
    tunnels: Arc<dyn crate::services::Tunnels>,
    tunnel_state: crate::tunnels::State,
    app_pages: Arc<dyn crate::services::AppPages>,
    apps: crate::apps::State,
    desktop: Arc<dyn crate::services::DesktopApps>,
    desktop_state: crate::desktop::State,
    remote: Arc<dyn RemoteAccess>,
    ssh: Arc<dyn RemoteHosts>,
    sandbox: Option<Arc<dyn Sandbox>>,
    long_runs: Arc<dyn LongRuns>,
    attachments: Arc<dyn crate::services::Attachments>,
    /// When Ovra last removed old attachments (`context::attachments`).
    attachments_tidied: std::sync::Mutex<Option<u64>>,
    containers: Arc<dyn crate::services::Containers>,
    debuggers: Arc<dyn crate::services::Debuggers>,
    long_run: crate::agents::long_runs::State,
    term_tools: crate::agents::term_tools::State,
    profiles: crate::agents::profile::Kept,
    debug: crate::agents::debug::State,
    logs: crate::logs::Logs,
    net: crate::net::Net,
    schedules: crate::schedules::State,
    shell: crate::shell::State,
}

/// A [`Core`] that does not keep it alive; sessions hold one so their IDE
/// tool calls can reach the core without a reference cycle.
#[derive(Debug, Clone)]
pub(crate) struct WeakCore {
    inner: std::sync::Weak<Inner>,
    events: broadcast::Sender<Event>,
}

impl WeakCore {
    /// One that never upgrades, for a test host.
    #[cfg(any(test, feature = "fakes"))]
    pub(crate) fn dangling(events: broadcast::Sender<Event>) -> Self {
        Self {
            inner: std::sync::Weak::new(),
            events,
        }
    }

    pub(crate) fn upgrade(&self) -> Option<Core> {
        Some(Core {
            inner: self.inner.upgrade()?,
            events: self.events.clone(),
        })
    }
}

/// One connection's view of the core (a window or a browser tab). It holds
/// the project it opened last; the core watches a project while any client
/// holds it, and dropping the client lets go of it.
#[derive(Debug)]
pub struct Client {
    core: Core,
    held: Mutex<Option<ProjectId>>,
    /// The paired phone's name, for a companion client (ADR 0014).
    phone: Option<String>,
    /// The sessions whose text it shows as it is written
    /// (`agents.watch_text`); `None` until it says, and it hears all.
    watching: Mutex<Option<HashSet<SessionId>>>,
}

impl Client {
    /// Handles one request on behalf of this client. A phone gets
    /// `forbidden` for anything outside `companion::allows`.
    pub async fn handle(&self, request: Request) -> Result<Response, ProtocolError> {
        let by = match &self.phone {
            None => DecidedBy::Person,
            Some(device) => {
                if !crate::companion::allows(&request) {
                    return Err(ProtocolError::new(
                        ErrorCode::Forbidden,
                        "this is not available from a phone",
                    ));
                }
                crate::companion::checked(&self.core, &request)?;
                DecidedBy::Phone {
                    device: device.clone(),
                }
            }
        };
        if let Request::Agents(AgentsRequest::WatchText { sessions }) = &request {
            // Before the answer reads what was written: a piece after it
            // reaches this client.
            *lock(&self.watching) = Some(sessions.iter().cloned().collect());
        }
        self.core.handle_for(request, &self.held, by).await
    }

    /// Whether this client gets `event`: a phone only gets
    /// `companion::shows`; text being written only for the sessions it
    /// watches, and the first piece of each message for the others.
    pub fn shows(&self, event: &Event) -> bool {
        if let Event::Agents(AgentsEvent::TextDelta { session, start, .. }) = event
            && !start
            && lock(&self.watching)
                .as_ref()
                .is_some_and(|watched| !watched.contains(session))
        {
            return false;
        }
        self.phone.is_none() || crate::companion::shows(event)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let held = lock(&self.held).take();
        if let Some(id) = held {
            self.core.release(&id);
            self.core.emit_projects_changed();
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Core {
    /// Starts building a core for a front-end mode (`tauri`, `headless`, ...).
    pub fn builder(mode: impl Into<String>) -> CoreBuilder {
        CoreBuilder {
            mode: mode.into(),
            projects: Arc::new(Unavailable("project store")),
            fs: Arc::new(Unavailable("file access")),
            opener: Arc::new(Unavailable("opening files externally")),
            terminals: Arc::new(Unavailable("terminals")),
            agents: Arc::new(Unavailable("agents")),
            sessions: Arc::new(Unavailable("keeping sessions")),
            worktrees: Arc::new(Unavailable("worktrees")),
            worktrees_dir: None,
            data_dir: None,
            git: Arc::new(Unavailable("git")),
            ide_tools: Arc::new(Unavailable("IDE tools")),
            secrets: Arc::new(Unavailable("keeping secrets")),
            audit: Arc::new(Unavailable("the audit log")),
            netproxy: None,
            lsp: Arc::new(Unavailable("language servers")),
            dev_servers: Arc::new(Unavailable("servers")),
            browser: Arc::new(Unavailable("the agent browser")),
            forge: Arc::new(Unavailable("pull requests")),
            resources: None,
            keep_awake: Arc::new(Unavailable("keeping the computer awake")),
            on_device: Arc::new(Unavailable("dictation")),
            power_source: None,
            pinned: Arc::new(Unavailable("fetching grammars")),
            backups: None,
            crash_reports: None,
            updates: None,
            extensions: Arc::new(Unavailable("extensions")),
            simulators: Arc::new(Unavailable("the iOS Simulator")),
            databases: Arc::new(Unavailable("databases")),
            code: Arc::new(Unavailable("Running code")),
            tunnels: Arc::new(Unavailable("public links")),
            app_pages: Arc::new(Unavailable("tool server screens")),
            desktop: Arc::new(Unavailable("desktop apps")),
            remote: Arc::new(Unavailable("phone access")),
            ssh: Arc::new(Unavailable("remote machines")),
            sandbox: None,
            long_runs: Arc::new(Unavailable("long runs")),
            attachments: Arc::new(Unavailable("attachments")),
            containers: Arc::new(Unavailable("containers")),
            debuggers: Arc::new(Unavailable("debuggers")),
        }
    }

    /// A core with no services wired, e.g. for transport tests.
    pub fn new(mode: impl Into<String>) -> Self {
        Self::builder(mode).build()
    }

    /// Subscribes to events pushed by the core.
    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    /// Waits for the next event for one subscriber. A subscriber that fell
    /// behind gets [`InfoEvent::Resync`] instead of the events it missed and
    /// keeps receiving; `None` means the core is gone.
    pub async fn next_event(rx: &mut broadcast::Receiver<Event>) -> Option<Event> {
        match rx.recv().await {
            Ok(event) => Some(event),
            Err(broadcast::error::RecvError::Lagged(skipped)) => {
                Some(InfoEvent::Resync { skipped }.into())
            }
            Err(broadcast::error::RecvError::Closed) => None,
        }
    }

    /// A handle services use to push events.
    pub fn sink(&self) -> EventSink {
        EventSink::new(self.events.clone())
    }

    /// Pushes an event to every subscriber.
    pub fn emit(&self, event: impl Into<Event>) {
        let event = event.into();
        // Before clients hear of it and read again: their reading must not
        // reuse a look from before the change (`orchestration::looks`).
        if let Event::Review(crate::protocol::review::ReviewEvent::Changed { id, .. }) = &event {
            self.orchestration_state().looks().forget_all();
            crate::orchestration::shadow_review(self, id);
        }
        // The task graph in the shadow follows every change of a task.
        if let Event::Orchestration(crate::protocol::orchestration::OrchestrationEvent::Changed {
            task,
            ..
        }) = &event
        {
            crate::orchestration::shadow_task(self, task.clone());
        }
        self.sink().emit(event);
    }

    pub(crate) fn downgrade(&self) -> WeakCore {
        WeakCore {
            inner: Arc::downgrade(&self.inner),
            events: self.events.clone(),
        }
    }

    /// A client for one connection; see [`Client`].
    pub fn connect(&self) -> Client {
        Client {
            core: self.clone(),
            held: Mutex::new(None),
            phone: None,
            watching: Mutex::new(None),
        }
    }

    /// A client for a paired phone named `device`: it may only use what
    /// `companion::allows`, and its answers are recorded as the phone's.
    /// `device` must be the name kept when the phone was paired, never one
    /// the phone sends later. Its transport must skip events for which
    /// [`Client::shows`] is false.
    pub fn connect_phone(&self, device: impl Into<String>) -> Client {
        Client {
            core: self.clone(),
            held: Mutex::new(None),
            phone: Some(device.into()),
            watching: Mutex::new(None),
        }
    }

    /// Handles one request as a single implicit client (tests, one-window
    /// front ends).
    pub async fn handle(&self, request: Request) -> Result<Response, ProtocolError> {
        self.handle_for(request, &self.inner.held, DecidedBy::Person)
            .await
    }

    async fn handle_for(
        &self,
        request: Request,
        held: &Mutex<Option<ProjectId>>,
        by: DecidedBy,
    ) -> Result<Response, ProtocolError> {
        // A front end built outside a runtime starts the clock here.
        crate::schedules::start_clock(self);
        // Each domain's future is boxed: unboxed, this future was as large
        // as the largest of them (23 KB in a debug build), copied on every
        // request.
        match request {
            Request::Info(InfoRequest::Get) => Ok(Response::Info(InfoResponse::Info(CoreInfo {
                name: "ovra".to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
                mode: self.inner.mode.clone(),
            }))),
            Request::Info(
                r @ (InfoRequest::Crash
                | InfoRequest::DismissCrash
                | InfoRequest::WindowError { .. }),
            ) => crate::crash::handle(self, r),
            Request::Info(r) => Box::pin(crate::backup::handle(self, r)).await,
            Request::Projects(r) => Box::pin(self.projects(r, held)).await,
            Request::Fs(r) => Box::pin(self.fs(r)).await,
            Request::Open(r) => self.open(r).await.map(|()| Response::Ok(OkResponse::Ok)),
            Request::Terminals(r) => Box::pin(self.terminals(r)).await,
            Request::Agents(r) => {
                Box::pin(agents::handle_agents(&self.agents_ctx(), r, by.clone())).await
            }
            Request::Permissions(PermissionsRequest::Answer {
                id,
                answer,
                always: true,
                prefix,
                saved_answers,
            }) => crate::policy::answer_always(self, &id, answer, prefix, saved_answers, by)
                .map(|()| Response::Ok(OkResponse::Ok)),
            Request::Permissions(r) => agents::handle_permissions(&self.agents_ctx(), r, by),
            Request::Review(r) => Box::pin(orchestration::review(self, r)).await,
            Request::Orchestration(r) => Box::pin(orchestration::orchestration(self, r)).await,
            Request::Board(r) => orchestration::board(self, r, &by),
            Request::Search(r) => search::handle(self, r),
            Request::Policy(r) => crate::policy::handle(self, r),
            Request::Secrets(r) => Box::pin(crate::secrets::handle(self, r)).await,
            Request::Audit(r) => crate::audit::handle(self, r),
            Request::Netproxy(r) => crate::netproxy::handle(self, r),
            Request::Git(r) => Box::pin(crate::git::handle(self, r)).await,
            Request::Lsp(r) => Box::pin(crate::lsp::handle(self, r)).await,
            Request::Servers(r) => Box::pin(crate::servers::handle(self, r)).await,
            Request::Browser(r) => Box::pin(crate::browser::handle(self, r)).await,
            Request::Pr(r) => Box::pin(crate::pr::handle(self, r)).await,
            Request::Power(r) => crate::power::handle(self, r),
            Request::OnDevice(r) => Box::pin(crate::ondevice::handle(self, r)).await,
            Request::Grammars(r) => Box::pin(crate::grammars::handle(self, r)).await,
            Request::Update(r) => Box::pin(crate::update::handle(self, r)).await,
            Request::Computer(r) => Box::pin(crate::computer::handle(self, r)).await,
            Request::Team(r) => Box::pin(crate::team::handle(self, r)).await,
            Request::Context(r) => Box::pin(crate::context::handle(self, r)).await,
            Request::Remote(r) => crate::remote::handle(self, r),
            Request::Setup(r) => Box::pin(crate::setup::handle(self, r)).await,
            Request::Catalog(r) => Box::pin(crate::catalog::handle(self, r)).await,
            Request::Ssh(r) => Box::pin(crate::ssh::handle(self, r)).await,
            Request::Schedules(r) => Box::pin(crate::schedules::handle(self, r)).await,
            Request::Shell(r) => Box::pin(crate::shell::handle(self, r)).await,
            Request::Coordinator(r) => {
                Box::pin(crate::orchestration::coordinator(self, r, &by)).await
            }
            Request::Stats(r) => Box::pin(crate::stats::handle(self, r)).await,
            Request::Simulator(r) => Box::pin(crate::simulator::handle(self, r)).await,
            Request::Db(r) => Box::pin(crate::db::handle(self, r)).await,
            Request::Tunnels(r) => crate::tunnels::handle(self, r),
            Request::Apps(r) => Box::pin(crate::apps::handle(self, r)).await,
            Request::Desktop(r) => crate::desktop::handle(self, r),
            Request::Ext(r) => Box::pin(crate::ext::handle::handle(self, r)).await,
            Request::Logs(r) => crate::logs::handle(self, r),
            Request::Profiles(r) => crate::agents::profile::handle(self, r),
            Request::Net(r) => crate::net::handle(self, r),
            Request::Debug(r) => crate::agents::debug::handle(self, r),
        }
    }

    #[cfg(test)]
    pub(crate) fn inner_sessions(&self) -> Arc<Sessions> {
        self.inner.sessions.clone()
    }

    pub(crate) fn sessions(&self) -> &Arc<Sessions> {
        &self.inner.sessions
    }

    pub(crate) fn shell(&self) -> &crate::shell::State {
        &self.inner.shell
    }

    pub(crate) fn schedules(&self) -> &crate::schedules::State {
        &self.inner.schedules
    }

    /// Whether a person is attached. A remote core without a client
    /// starts nothing scheduled (`docs/specs/ssh-remotes.md`, section 6);
    /// every other core is always attended.
    pub fn set_attended(&self, attended: bool) {
        self.inner
            .schedules
            .unattended
            .store(!attended, std::sync::atomic::Ordering::Relaxed);
    }

    /// Continues the work Ovra's last run left in the middle when it quit
    /// or crashed: tasks' leads and parts, long runs' waits, the person's
    /// own sessions (`docs/specs/stuck-and-resume.md`). Call once, after
    /// the core is built; a part with no free place waits for one. Also
    /// moves projects' old attachment folders into Ovra's data folder and
    /// removes old attachments (`docs/specs/attachments.md`).
    pub async fn go_on_after_restart(&self) {
        crate::context::attachments::after_restart(self);
        orchestration::go_on_after_restart(self).await;
    }

    /// What to ask before Ovra quits: quitting stops every agent at work,
    /// with the commands it left in the background, until Ovra opens
    /// again. `None` when nothing would stop.
    pub fn quit_warning(&self) -> Option<String> {
        let (working, background) = self.inner.sessions.at_work();
        let agents = working + background;
        if agents == 0 {
            return None;
        }
        let who = match agents {
            1 => "An agent is".to_owned(),
            n => format!("{n} agents are"),
        };
        let what = if background > 0 {
            "Quitting stops them, with the commands they run in the background. They go on when Ovra opens again."
        } else {
            "Quitting stops them. They go on when Ovra opens again."
        };
        Some(format!("{who} still working. {what}"))
    }

    /// Whether an agent session, a dev server or a shell still runs: a
    /// remote core without a client stays while one does.
    pub fn runs_anything(&self) -> bool {
        self.inner.sessions.not_ended_any()
            || self.inner.dev_servers.any_running()
            || self.inner.terminals.running() > 0
    }

    pub(crate) fn orchestration_state(&self) -> &Orchestration {
        &self.inner.orchestration
    }

    pub(crate) fn worktrees(&self) -> &dyn Worktrees {
        self.inner.worktrees.as_ref()
    }

    pub(crate) fn git_service(&self) -> &dyn GitService {
        self.inner.git.as_ref()
    }

    pub(crate) fn agent_runtime(&self) -> &dyn AgentRuntime {
        self.inner.agents.as_ref()
    }

    pub(crate) fn fs_service(&self) -> &dyn FsService {
        self.inner.fs.as_ref()
    }

    pub(crate) fn searches(&self) -> &Searches {
        &self.inner.searches
    }

    pub(crate) fn clones(&self) -> &Clones {
        &self.inner.clones
    }

    pub(crate) fn secrets_store(&self) -> Arc<dyn Secrets> {
        self.inner.secrets.clone()
    }

    pub(crate) async fn changing_secrets(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.inner.changing_secrets.lock().await
    }

    pub(crate) fn audit_log(&self) -> &dyn AuditLog {
        self.inner.audit.as_ref()
    }

    pub(crate) fn language_servers(&self) -> &dyn LanguageServers {
        self.inner.lsp.as_ref()
    }

    pub(crate) fn lsp_servers(&self) -> &crate::lsp::Servers {
        &self.inner.lsp_servers
    }

    pub(crate) fn attachments(&self) -> &dyn crate::services::Attachments {
        self.inner.attachments.as_ref()
    }

    pub(crate) fn attachments_tidied(&self) -> &std::sync::Mutex<Option<u64>> {
        &self.inner.attachments_tidied
    }

    /// Whether this core is a remote machine's side (ADR 0016), where full
    /// access is never given (ADR 0019).
    pub(crate) fn long_runs(&self) -> &dyn LongRuns {
        self.inner.long_runs.as_ref()
    }

    pub(crate) fn containers(&self) -> &dyn crate::services::Containers {
        self.inner.containers.as_ref()
    }

    pub(crate) fn long_runs_shared(&self) -> Arc<dyn LongRuns> {
        self.inner.long_runs.clone()
    }

    pub(crate) fn debuggers(&self) -> Arc<dyn crate::services::Debuggers> {
        self.inner.debuggers.clone()
    }

    pub(crate) fn long_run_state(&self) -> &crate::agents::long_runs::State {
        &self.inner.long_run
    }

    pub(crate) fn debug_state(&self) -> &crate::agents::debug::State {
        &self.inner.debug
    }

    pub(crate) fn term_state(&self) -> &crate::agents::term_tools::State {
        &self.inner.term_tools
    }

    pub(crate) fn profiles(&self) -> &crate::agents::profile::Kept {
        &self.inner.profiles
    }

    /// The log of tasks and projects (`docs/specs/logs.md`).
    pub(crate) fn logs(&self) -> &crate::logs::Logs {
        &self.inner.logs
    }

    /// The network requests of tasks (`docs/specs/network-tab.md`).
    pub(crate) fn net(&self) -> &crate::net::Net {
        &self.inner.net
    }

    pub(crate) fn sandbox(&self) -> Option<&Arc<dyn Sandbox>> {
        self.inner.sandbox.as_ref()
    }

    pub(crate) fn data_dir(&self) -> Option<&Path> {
        self.inner.data_dir.as_deref()
    }

    pub(crate) fn on_remote_machine(&self) -> bool {
        self.inner.mode == "remote"
    }

    /// The highest level a task may have here: any on the person's own
    /// computer; on a remote machine Auto, or Bypass with its "Bypass on
    /// this machine" switch (ADR 0016, amendment 2026-12-07). Read at each
    /// use, so turning the switch off holds at once. Auto when the
    /// settings cannot be read.
    pub(crate) fn level_cap(&self) -> AccessLevel {
        if !self.on_remote_machine() {
            return AccessLevel::Bypass;
        }
        let bypass = self
            .project_store()
            .agent_settings()
            .is_ok_and(|s| s.access_switches.machine_bypass);
        if bypass {
            AccessLevel::Bypass
        } else {
            AccessLevel::Auto
        }
    }

    /// Whether a task may have `level` here ([`Self::level_cap`]).
    pub(crate) fn allows_level(&self, level: AccessLevel) -> bool {
        level <= self.level_cap()
    }

    /// Whether this machine runs tasks below Auto as Auto because it has
    /// no working sandbox: always on the person's computer, on a remote
    /// machine only with its "Run without a sandbox" switch.
    pub(crate) fn runs_without_sandbox(&self) -> bool {
        !self.on_remote_machine()
            || self
                .project_store()
                .agent_settings()
                .is_ok_and(|s| s.access_switches.machine_unsandboxed)
    }

    /// Whether a project added now starts at Auto (ADR 0032): in the
    /// person's own app, desktop or headless. Never on a remote machine;
    /// a core built for tests keeps ADR 0019's suggestion, so tests start
    /// from a level that asks.
    fn suggests_auto(&self) -> bool {
        matches!(self.inner.mode.as_str(), "tauri" | "headless")
    }

    pub(crate) fn remote(&self) -> &dyn RemoteAccess {
        self.inner.remote.as_ref()
    }

    pub(crate) fn ssh(&self) -> &dyn RemoteHosts {
        self.inner.ssh.as_ref()
    }

    pub(crate) fn ext(&self) -> &crate::ext::handle::State {
        &self.inner.ext
    }

    pub(crate) fn updates(&self) -> &crate::update::State {
        &self.inner.updates
    }

    pub(crate) fn power(&self) -> &crate::power::State {
        &self.inner.power
    }

    pub(crate) fn on_device(&self) -> &Arc<dyn crate::services::OnDevice> {
        &self.inner.on_device
    }

    pub(crate) fn battery(&self) -> &crate::computer::battery::Battery {
        &self.inner.battery
    }

    pub(crate) fn backups(&self) -> &crate::backup::State {
        &self.inner.backups
    }

    pub(crate) fn crash(&self) -> &crate::crash::State {
        &self.inner.crash
    }

    pub(crate) fn pinned(&self) -> &Arc<dyn crate::services::PinnedFiles> {
        &self.inner.pinned
    }

    pub(crate) fn opener(&self) -> &Arc<dyn Opener> {
        &self.inner.opener
    }

    pub(crate) fn terminal_service(&self) -> &dyn TerminalService {
        self.inner.terminals.as_ref()
    }

    pub(crate) fn simulators(&self) -> &dyn Simulators {
        self.inner.simulators.as_ref()
    }

    pub(crate) fn databases(&self) -> &dyn Databases {
        self.inner.databases.as_ref()
    }

    pub(crate) fn code_runner(&self) -> &dyn crate::services::CodeRunner {
        self.inner.code.as_ref()
    }

    pub(crate) fn tunnels(&self) -> &dyn crate::services::Tunnels {
        self.inner.tunnels.as_ref()
    }

    pub(crate) fn desktop(&self) -> &dyn crate::services::DesktopApps {
        self.inner.desktop.as_ref()
    }

    pub(crate) fn desktop_state(&self) -> &crate::desktop::State {
        &self.inner.desktop_state
    }

    pub(crate) fn app_pages(&self) -> &dyn crate::services::AppPages {
        self.inner.app_pages.as_ref()
    }

    pub(crate) fn apps(&self) -> &crate::apps::State {
        &self.inner.apps
    }

    pub(crate) fn tunnel_state(&self) -> &crate::tunnels::State {
        &self.inner.tunnel_state
    }

    pub(crate) fn db_state(&self) -> &crate::db::State {
        &self.inner.db
    }

    pub(crate) fn places(&self) -> &crate::places::Places {
        &self.inner.places
    }

    pub(crate) fn simulator_state(&self) -> &crate::simulator::State {
        &self.inner.simulator
    }

    pub(crate) fn audit_state(&self) -> &crate::audit::State {
        &self.inner.audit_state
    }

    pub(crate) fn forge(&self) -> &dyn Forge {
        self.inner.forge.as_ref()
    }

    /// The services `setup.check` asks, each its own handle so the checks
    /// can run at once.
    pub(crate) fn setup_services(&self) -> crate::setup::Services {
        crate::setup::Services {
            agents: self.inner.agents.clone(),
            projects: self.inner.projects.clone(),
            git: self.inner.git.clone(),
            forge: self.inner.forge.clone(),
            sandbox: self.inner.sandbox.clone(),
        }
    }

    /// Whether this core's sandbox is on, works now, and can hold the
    /// shell commands of an agent that runs outside it.
    pub(crate) fn sandbox_contains_commands(&self) -> bool {
        self.inner.sandbox.as_ref().is_some_and(|s| {
            s.contains_shell_commands() && matches!(s.status(), SandboxStatus::Available { .. })
        })
    }

    pub(crate) fn dev_servers(&self) -> &DevServerState {
        &self.inner.dev_servers
    }

    pub(crate) fn resources(&self) -> &crate::resources::Resources {
        &self.inner.resources
    }

    pub(crate) fn browser_state(&self) -> &crate::browser::BrowserState {
        &self.inner.browser
    }

    pub(crate) fn project_store(&self) -> &dyn ProjectStore {
        self.inner.projects.as_ref()
    }

    pub(crate) fn agents_ctx(&self) -> agents::Ctx<'_> {
        agents::Ctx {
            sessions: &self.inner.sessions,
            runtime: self.inner.agents.as_ref(),
            projects: self.inner.projects.as_ref(),
            secrets: self.inner.secrets.as_ref(),
            terminals: self.inner.terminals.as_ref(),
            sink: self.sink(),
        }
    }

    async fn terminals(&self, request: TerminalsRequest) -> Result<Response, ProtocolError> {
        let terminals = &self.inner.terminals;
        match request {
            TerminalsRequest::Open {
                project,
                size,
                cwd,
                session,
                run,
            } => {
                let root = self.root(&project)?;
                let cwd = match (session, cwd) {
                    (Some(session), _) => {
                        crate::servers::place(self, &project, Some(&session))?.dir
                    }
                    (None, Some(cwd)) => self.folder_in(&root, RelPath::parse(&cwd)?).await?,
                    (None, None) => root,
                };
                let id = match run {
                    None => terminals.open(cwd, size, self.sink())?,
                    Some(words) => {
                        let mut words = words.into_iter().map(std::ffi::OsString::from);
                        let Some(program) = words.next().filter(|p| !p.is_empty()) else {
                            return Err(ProtocolError::new(
                                ErrorCode::BadRequest,
                                "a command to run needs a program",
                            ));
                        };
                        let line = CommandLine {
                            program: PathBuf::from(program),
                            args: words.collect(),
                            env: Vec::new(),
                            cwd,
                        };
                        terminals.open_command(line, size, self.sink())?
                    }
                };
                return Ok(Response::Terminals(TerminalsResponse::Opened { id }));
            }
            TerminalsRequest::Input { id, data } => terminals.input(&id, &data)?,
            TerminalsRequest::Resize { id, size } => terminals.resize(&id, size)?,
            TerminalsRequest::Close { id } => {
                self.terminal_closed(&id);
                terminals.close(&id)?;
            }
            TerminalsRequest::Scrollback { id } => {
                let (data, seq) = terminals.scrollback(&id)?;
                return Ok(Response::Terminals(TerminalsResponse::Scrollback {
                    data,
                    seq,
                }));
            }
            TerminalsRequest::Commands => {
                return Ok(Response::Terminals(TerminalsResponse::Commands {
                    commands: terminals.commands(),
                }));
            }
            TerminalsRequest::Agents => {
                return Ok(Response::Terminals(TerminalsResponse::Agents {
                    terminals: self.agent_terminals(),
                }));
            }
            TerminalsRequest::Take { id, taken } => self.take_terminal(&id, taken)?,
        }
        Ok(Response::Ok(OkResponse::Ok))
    }

    /// The absolute path of `path` when it is a folder in the project: its
    /// parent lists it as a directory, so a file or a symlink is refused.
    async fn folder_in(&self, root: &Path, path: RelPath) -> Result<PathBuf, ProtocolError> {
        if path.is_root() {
            return Ok(root.to_path_buf());
        }
        let (parent, name) = path
            .as_str()
            .rsplit_once('/')
            .unwrap_or(("", path.as_str()));
        let listing = self
            .inner
            .fs
            .list_dir(root.to_path_buf(), RelPath::parse(parent)?)
            .await?;
        let is_dir = listing
            .entries
            .iter()
            .any(|e| e.name == name && e.kind == EntryKind::Dir);
        if !is_dir {
            return Err(ProtocolError::new(
                ErrorCode::NotFound,
                format!("no folder {:?} in the project", path.as_str()),
            ));
        }
        Ok(path.under(root))
    }

    /// Takes a reference on a project, watching it if it was not open.
    pub(crate) fn acquire(&self, id: &ProjectId, root: PathBuf) -> Result<(), ProtocolError> {
        let mut open = lock(&self.inner.open);
        if !open.contains_key(id) {
            let looks = self.orchestration_state().looks();
            looks.watching(root.clone(), id.clone(), self.subscribe());
            // A folder that is gone (moved, or taken away by an agent's
            // `git worktree remove`) still opens, unwatched: the project's
            // tasks, their copies and reviews live outside it and must stay
            // reachable, or its rows in the list open nothing.
            match self.inner.fs.watch(id.clone(), root, self.sink()) {
                Err(e) if e.code != ErrorCode::NotFound => {
                    looks.unwatched(id);
                    return Err(e);
                }
                _ => {}
            }
        }
        *open.entry(id.clone()).or_insert(0) += 1;
        Ok(())
    }

    /// Whether a window or a running session holds the project open.
    pub(crate) fn is_open(&self, id: &ProjectId) -> bool {
        lock(&self.inner.open).contains_key(id)
    }

    /// Drops a reference; the last one stops watching.
    pub(crate) fn release(&self, id: &ProjectId) {
        let mut open = lock(&self.inner.open);
        if let Some(count) = open.get_mut(id) {
            *count -= 1;
            if *count == 0 {
                open.remove(id);
                self.inner.fs.unwatch(id);
                self.orchestration_state().looks().unwatched(id);
            }
        }
    }

    async fn projects(
        &self,
        request: ProjectsRequest,
        held: &Mutex<Option<ProjectId>>,
    ) -> Result<Response, ProtocolError> {
        let store = &self.inner.projects;
        let response = match request {
            ProjectsRequest::List => store.list().map(ProjectsResponse::List),
            ProjectsRequest::Add { root } => {
                let root = PathBuf::from(root);
                if !root.is_absolute() {
                    return Err(ProtocolError::new(
                        ErrorCode::BadRequest,
                        "project root must be an absolute path",
                    ));
                }
                let project = self.add_project(&root)?;
                self.emit_projects_changed();
                Ok(ProjectsResponse::Project(project))
            }
            ProjectsRequest::Remove { id } => {
                let changing = self.changing_secrets().await;
                let root = std::path::PathBuf::from(store.get(&id)?.root);
                // A task across repositories still has its copy of it.
                crate::orchestration::refuse_linked(self, &id)?;
                // Its task copies go now or never: its tasks go with it.
                crate::orchestration::before_project_removed(self, &id).await?;
                // Its id is never reused, so its secrets could not be
                // listed again: they go first, and a keychain error keeps
                // the project.
                crate::secrets::remove_project(self, &id).await?;
                store.remove(&id)?;
                drop(changing);
                agents::stop_project(&self.agents_ctx(), &id);
                crate::lsp::stop_project(self, &id);
                crate::ext::background::stop_off(self).await;
                crate::schedules::forget_project(self, &id);
                crate::orchestration::forget_ready_copy(self, &id, &root);
                // Clients still holding it let go of nothing when they close.
                if lock(&self.inner.open).remove(&id).is_some() {
                    self.inner.fs.unwatch(&id);
                    self.orchestration_state().looks().unwatched(&id);
                }
                self.emit_projects_changed();
                Ok(ProjectsResponse::List(store.list()?))
            }
            ProjectsRequest::Open { id } => {
                let project = store.touch(&id)?;
                let mut held = lock(held);
                if held.as_ref() != Some(&id) {
                    self.acquire(&id, PathBuf::from(&project.root))?;
                    if let Some(previous) = held.replace(id) {
                        self.release(&previous);
                    }
                }
                drop(held);
                self.emit_projects_changed();
                Ok(ProjectsResponse::Project(project))
            }
            ProjectsRequest::Trust {
                id,
                trusted,
                fingerprint,
            } => {
                let reviewed = fingerprint.clone().filter(|_| trusted);
                // Read before the fingerprint check: what turns on is what was reviewed.
                let servers = match trusted {
                    true => crate::catalog::servers::definitions(self, self.root(&id)?).await,
                    false => serde_json::Map::new(),
                };
                let before = store.trusted_config(&id)?;
                let project = agents::trust(&self.agents_ctx(), &id, trusted, fingerprint).await?;
                if project.trusted {
                    let now = store.trusted_config(&id)?;
                    let added = crate::catalog::servers::added(before.as_ref(), now.as_ref());
                    crate::catalog::servers::trusted(self, &id, &servers, &added).await;
                } else {
                    crate::lsp::stop_project(self, &id);
                    crate::ext::background::stop_off(self).await;
                }
                // Trusting stores exactly the fingerprint the person reviewed.
                let event = AuditEvent::TrustChanged {
                    trusted: project.trusted,
                    fingerprint: reviewed.filter(|_| project.trusted),
                };
                crate::audit::record(self, &id, None, event);
                self.emit_projects_changed();
                if !project.trusted {
                    // Said, not hidden: a server left on would still load.
                    crate::catalog::servers::untrusted(self, &id).await?;
                }
                Ok(ProjectsResponse::Project(project))
            }
            ProjectsRequest::SetShown { shown } => {
                let before = lock(&self.inner.shown)
                    .as_ref()
                    .map(|s| s.hidden.clone())
                    .unwrap_or_default();
                crate::orchestration::archived(self, &before, &shown.hidden);
                *lock(&self.inner.shown) = Some(shown.clone());
                self.emit(ProjectsEvent::Shown(shown));
                return Ok(Response::Ok(OkResponse::Ok));
            }
            ProjectsRequest::Shown => Ok(ProjectsResponse::Shown(lock(&self.inner.shown).clone())),
            ProjectsRequest::GetState { id } => store
                .state(&id)
                .map(|state| crate::crash::tabs_on_start(self, &id, state))
                .map(ProjectsResponse::State),
            ProjectsRequest::SetState { id, state } => {
                let tabs = state.open_files.is_some() || state.second_group.is_some();
                store.update_state(&id, checked_patch(state)?)?;
                if tabs {
                    crate::crash::tabs_written(self, &id);
                }
                return Ok(Response::Ok(OkResponse::Ok));
            }
            ProjectsRequest::Folders { path } => {
                let path = path.map(PathBuf::from);
                if path.as_ref().is_some_and(|p| !p.is_absolute()) {
                    return Err(ProtocolError::new(
                        ErrorCode::BadRequest,
                        "folder path must be an absolute path",
                    ));
                }
                self.inner
                    .fs
                    .list_folders(path)
                    .await
                    .map(ProjectsResponse::Folders)
            }
            ProjectsRequest::Create { parent, name } => {
                let parent = PathBuf::from(parent);
                if !parent.is_absolute() {
                    return Err(ProtocolError::new(
                        ErrorCode::BadRequest,
                        "the folder for a new project must be an absolute path",
                    ));
                }
                let name = new_folder_name(&name)?;
                // Should adding fail, the empty folder stays and the same
                // name then answers `conflict`; Choose folder opens it.
                let root = self.inner.fs.create_folder(parent, name).await?;
                let project = self.add_project(&root)?;
                self.emit_projects_changed();
                Ok(ProjectsResponse::Project(project))
            }
            ProjectsRequest::Clone { url, parent, name } => {
                let name = new_folder_name(&name)?;
                let id = crate::cloning::start(self, url, PathBuf::from(parent), name)?;
                Ok(ProjectsResponse::CloneStarted { id })
            }
            ProjectsRequest::CloneCancel { id } => {
                crate::cloning::cancel(self, id);
                return Ok(Response::Ok(OkResponse::Ok));
            }
            ProjectsRequest::Groups => self.groups().map(|g| ProjectsResponse::Groups(g.list)),
            ProjectsRequest::Group { name, projects } => {
                for id in &projects {
                    store.get(id)?;
                }
                let group = self.change_groups(|g| crate::groups::create(g, &name, projects))?;
                Ok(ProjectsResponse::Group(group))
            }
            ProjectsRequest::RenameGroup { id, name } => {
                self.change_groups(|g| crate::groups::rename(g, &id, &name))?;
                return Ok(Response::Ok(OkResponse::Ok));
            }
            ProjectsRequest::SetReadOnly { id, read_only } => {
                store.get(&id)?;
                // What works there now would go on writing.
                // A task elsewhere with a copy of it counts too. A start in
                // flight past this check still meets the policy's deny.
                let working = self
                    .sessions()
                    .list(&id)
                    .iter()
                    .any(|s| !s.status.is_ended())
                    || crate::orchestration::works_with(self, &id);
                if read_only && working {
                    return Err(ProtocolError::new(
                        ErrorCode::Conflict,
                        "agents work in this project: stop them first",
                    ));
                }
                self.change_groups(|g| crate::groups::set_read_only(g, &id, read_only))?;
                return Ok(Response::Ok(OkResponse::Ok));
            }
            ProjectsRequest::Ungroup { id } => {
                self.change_groups(|g| crate::groups::ungroup(g, &id))?;
                return Ok(Response::Ok(OkResponse::Ok));
            }
            ProjectsRequest::Move { id, group, before } => {
                store.get(&id)?;
                self.change_groups(|g| {
                    crate::groups::move_project(g, &id, group.as_ref(), before.as_ref())
                })?;
                return Ok(Response::Ok(OkResponse::Ok));
            }
            ProjectsRequest::Rename { id, name } => {
                let project = store.rename(&id, &crate::groups::checked_name(&name)?)?;
                self.emit_projects_changed();
                Ok(ProjectsResponse::Project(project))
            }
            ProjectsRequest::Relocate { id, root } => {
                let root = PathBuf::from(root);
                if !root.is_absolute() {
                    return Err(ProtocolError::new(
                        ErrorCode::BadRequest,
                        "project root must be an absolute path",
                    ));
                }
                if lock(&self.inner.open).contains_key(&id) {
                    return Err(ProtocolError::new(
                        ErrorCode::Conflict,
                        "the project is open",
                    ));
                }
                let project = store.relocate(&id, &root)?;
                self.emit_projects_changed();
                Ok(ProjectsResponse::Project(project))
            }
        };
        response.map(Response::Projects)
    }

    /// Whether agents only read `project` (ADR 0038): no agent starts or
    /// acts in it. Groups that cannot be read hold none, as the list shows.
    pub(crate) fn read_only(&self, project: &ProjectId) -> bool {
        self.groups()
            .is_ok_and(|groups| crate::groups::is_read_only(&groups, project))
    }

    /// The folders of the projects agents only read (ADR 0038).
    pub(crate) fn read_only_roots(&self) -> Vec<String> {
        let Ok(groups) = self.groups() else {
            tracing::warn!("the groups could not be read: no project counts as read only");
            return Vec::new();
        };
        groups
            .list
            .iter()
            .flat_map(|g| &g.read_only)
            .filter_map(|id| self.inner.projects.get(id).ok().map(|p| p.root))
            .collect()
    }

    /// The groups, without projects no longer known (ADR 0038).
    pub(crate) fn groups(&self) -> Result<crate::protocol::projects::Groups, ProtocolError> {
        let store = &self.inner.projects;
        let known: Vec<ProjectId> = store.list()?.into_iter().map(|p| p.id).collect();
        Ok(crate::groups::pruned(store.groups()?, &known))
    }

    /// Changes the groups under one lock, keeps them and tells the clients.
    pub(crate) fn change_groups<T>(
        &self,
        change: impl FnOnce(&mut crate::protocol::projects::Groups) -> Result<T, ProtocolError>,
    ) -> Result<T, ProtocolError> {
        let _one_at_a_time = lock(&self.inner.groups_lock);
        let mut groups = self.groups()?;
        let out = change(&mut groups)?;
        self.inner.projects.set_groups(&groups)?;
        drop(_one_at_a_time);
        self.emit_projects_changed();
        Ok(out)
    }

    /// Adds the folder a clone made as a project the person does not trust:
    /// a project once kept at that path (its folder since deleted) loses
    /// its trust, as what is there now is new code. Either way its tasks
    /// run below Auto until the person raises its level
    /// ([`crate::policy::access::suggested_cloned`]).
    pub(crate) fn add_cloned(
        &self,
        root: &std::path::Path,
    ) -> Result<crate::protocol::projects::Project, ProtocolError> {
        let store = &self.inner.projects;
        let known: Vec<_> = store.list()?.into_iter().map(|p| p.id).collect();
        let mut project = store.add(root)?;
        // Trust goes first: a later step that fails leaves no old trust.
        if project.trusted {
            project = store.set_trusted(&project.id, None)?;
            let event = AuditEvent::TrustChanged {
                trusted: false,
                fingerprint: None,
            };
            crate::audit::record(self, &project.id, None, event);
        }
        let status = self.inner.sandbox.as_ref().map(|s| s.status());
        let cloned = crate::policy::access::suggested_cloned(status.as_ref());
        let stored = known
            .contains(&project.id)
            .then(|| store.policy(&project.id))
            .transpose()?;
        let policy = match stored.clone() {
            Some(stored) => crate::policy::access::at_most_cloned(stored, cloned),
            None => cloned,
        };
        if stored.is_some() {
            // Tasks of the project once at that path step down to it, even
            // ones the person set looser: they would run on the new code.
            // First, so a store that fails below leaves none above it.
            let level = crate::policy::access::level(&policy);
            crate::agents::access::clamp(&self.agents_ctx(), self, &project.id, level);
        }
        if Some(&policy) != stored.as_ref() {
            store.set_policy(&project.id, &policy)?;
            self.emit(crate::protocol::policy::PolicyEvent::Changed {
                project: project.id.clone(),
            });
            let event = AuditEvent::PolicyChanged {
                policy: policy.clone(),
            };
            crate::audit::record(self, &project.id, None, event);
        }
        self.emit_projects_changed();
        Ok(project)
    }

    /// Adds the project at `root`. One that is new gets the access level
    /// suggested for this computer (ADR 0019, D1); a known one keeps its own.
    fn add_project(
        &self,
        root: &std::path::Path,
    ) -> Result<crate::protocol::projects::Project, ProtocolError> {
        let store = &self.inner.projects;
        let known: Vec<_> = store.list()?.into_iter().map(|p| p.id).collect();
        let project = store.add(root)?;
        if !known.contains(&project.id) {
            self.first_policy(&project.id)?;
        }
        Ok(project)
    }

    /// Gives a project new here the policy a new project gets.
    pub(crate) fn first_policy(&self, id: &ProjectId) -> Result<(), ProtocolError> {
        let status = self.inner.sandbox.as_ref().map(|s| s.status());
        let policy = crate::policy::access::suggested(status.as_ref(), self.suggests_auto());
        self.inner.projects.set_policy(id, &policy)?;
        crate::audit::record(self, id, None, AuditEvent::PolicyChanged { policy });
        Ok(())
    }

    /// Adds the folder at `root` to the person's projects, as their own
    /// `projects.add` does, for a `start_task` the person allowed.
    pub(crate) fn add_project_for_task(
        &self,
        root: &std::path::Path,
    ) -> Result<crate::protocol::projects::Project, ProtocolError> {
        let project = self.add_project(root)?;
        self.emit_projects_changed();
        Ok(project)
    }

    /// Tells clients the project list changed, after a `start_task` took
    /// back a project it opened.
    pub(crate) fn projects_changed_for_task(&self) {
        self.emit_projects_changed();
    }

    pub(crate) fn emit_projects_changed(&self) {
        let open = lock(&self.inner.open).keys().cloned().collect();
        self.emit(ProjectsEvent::Changed { open });
    }

    /// Held while `project` syncs with its remote; see `Inner::syncing`.
    pub(crate) async fn syncing_remote(
        &self,
        project: &ProjectId,
    ) -> tokio::sync::OwnedMutexGuard<()> {
        let one = lock(&self.inner.syncing)
            .entry(project.clone())
            .or_default()
            .clone();
        one.lock_owned().await
    }

    pub(crate) fn root(&self, project: &ProjectId) -> Result<PathBuf, ProtocolError> {
        Ok(PathBuf::from(self.inner.projects.get(project)?.root))
    }

    /// The project's folder, or with `session` the folder where that agent
    /// of the project works (its copy, or the project's for one in the
    /// project folder): what the person's read-only requests look at
    /// (`docs/specs/agent-folder.md`).
    pub(crate) fn folder(
        &self,
        project: &ProjectId,
        session: Option<&SessionId>,
    ) -> Result<PathBuf, ProtocolError> {
        Ok(crate::servers::place(self, project, session)?.dir)
    }

    async fn fs(&self, request: FsRequest) -> Result<Response, ProtocolError> {
        let fs = &self.inner.fs;
        let response = match request {
            FsRequest::ListDir {
                project,
                path,
                session,
            } => {
                let (root, path) = (
                    self.folder(&project, session.as_ref())?,
                    RelPath::parse(&path)?,
                );
                fs.list_dir(root, path).await.map(FsResponse::Dir)
            }
            FsRequest::ReadFile {
                project,
                path,
                session,
            } => {
                // A chip's or an older conversation's name of an attachment,
                // which lives in Ovra's data folder (`docs/specs/attachments.md`).
                let attachment = crate::context::attachments::of(&path)
                    .and_then(|rel| Some((self.inner.attachments.folder(&project)?, rel)));
                let (root, rel) = (
                    self.folder(&project, session.as_ref())?,
                    RelPath::parse(&path)?,
                );
                match attachment {
                    Some((folder, name)) => {
                        let mut file = fs.read_file(folder, name).await?;
                        file.path = path;
                        Ok(FsResponse::File(file))
                    }
                    None => fs.read_file(root, rel).await.map(FsResponse::File),
                }
            }
            FsRequest::ReadOutside { path } => {
                let (folder, name, is_folder) = self.outside(&path).await?;
                if is_folder {
                    Ok(FsResponse::Dir(DirListing {
                        path,
                        entries: Vec::new(),
                    }))
                } else {
                    let mut file = fs.read_file(folder, name).await?;
                    self.still_shown(&path).await?;
                    file.path = path;
                    Ok(FsResponse::File(file))
                }
            }
            FsRequest::ReadPart {
                project,
                path,
                offset,
            } => {
                let mime = part_mime(&path).ok_or_else(|| {
                    ProtocolError::new(
                        ErrorCode::BadRequest,
                        "only a video or a picture is read in parts",
                    )
                })?;
                let (root, name) = match &project {
                    Some(project) => (self.root(project)?, file_path(&path)?),
                    None => match self.outside(&path).await? {
                        (_, _, true) => {
                            return Err(ProtocolError::new(ErrorCode::BadRequest, "name a file"));
                        }
                        (folder, name, false) => (folder, name),
                    },
                };
                let (bytes, size) = fs.read_part(root, name, offset, MAX_PART).await?;
                if project.is_none() {
                    self.still_shown(&path).await?;
                }
                use base64::Engine as _;
                Ok(FsResponse::Part(FilePart {
                    size,
                    mime: mime.to_owned(),
                    base64: base64::engine::general_purpose::STANDARD.encode(bytes),
                }))
            }
            FsRequest::ListFiles {
                project,
                offset,
                limit,
                session,
            } => {
                let limit = limit.unwrap_or(MAX_FILES_PAGE).min(MAX_FILES_PAGE);
                fs.list_files(self.folder(&project, session.as_ref())?, offset, limit)
                    .await
                    .map(FsResponse::Files)
            }
            FsRequest::WriteFile {
                project,
                path,
                text,
                expected_mtime_ms,
            } => {
                let (root, path) = (self.root(&project)?, RelPath::parse(&path)?);
                if path.is_root() {
                    return Err(ProtocolError::new(
                        ErrorCode::BadRequest,
                        "cannot write the project root",
                    ));
                }
                let saved = path.as_str().to_owned();
                let written = fs.write_file(root, path, text, expected_mtime_ms).await?;
                // The person saved it: never the direct agent's alone.
                self.inner.sessions.direct.person_saved(&project, &saved);
                // The project's own folder, never a task's copy.
                let what = crate::ext::background::Happened::FileSaved { path: saved };
                crate::ext::background::happened(self, &project, what);
                Ok(FsResponse::Written { mtime_ms: written })
            }
            FsRequest::Create { project, path, dir } => {
                let (root, path) = (self.root(&project)?, editable(&path)?);
                fs.create(root, path.clone(), dir).await?;
                self.changed_by_person(&project, [&path]);
                return Ok(Response::Ok(OkResponse::Ok));
            }
            FsRequest::Rename { project, from, to } => {
                let root = self.root(&project)?;
                let (from, to) = (editable(&from)?, editable(&to)?);
                not_into_itself(&from, &to)?;
                fs.rename(root, from.clone(), to.clone()).await?;
                self.changed_by_person(&project, [&from, &to]);
                return Ok(Response::Ok(OkResponse::Ok));
            }
            FsRequest::Copy { project, from, to } => {
                let root = self.root(&project)?;
                let (from, to) = (editable(&from)?, editable(&to)?);
                not_into_itself(&from, &to)?;
                fs.copy(root, from, to.clone()).await?;
                self.changed_by_person(&project, [&to]);
                return Ok(Response::Ok(OkResponse::Ok));
            }
            FsRequest::Trash { project, paths } => {
                let root = self.root(&project)?;
                let paths = paths
                    .iter()
                    .map(|p| editable(p))
                    .collect::<Result<Vec<_>, _>>()?;
                fs.trash(root, paths.clone()).await?;
                self.changed_by_person(&project, &paths);
                return Ok(Response::Ok(OkResponse::Ok));
            }
        };
        response.map(Response::Fs)
    }

    /// Where a drop the desktop app copies for a message box goes: the
    /// project's attachments folder in Ovra's data, made
    /// (`docs/specs/attachments.md`). Each copied path `p` there is named
    /// `.ovra-attachments/<p>` in a chip.
    pub fn attachments_folder(&self, project: &ProjectId) -> Result<PathBuf, ProtocolError> {
        self.project_store().get(project)?;
        crate::context::attachments::readable(self, project).ok_or_else(|| {
            ProtocolError::new(ErrorCode::Unavailable, "attachments are not kept here")
        })
    }

    /// The name a chip gives the attachment at `path` of the project's
    /// attachments folder.
    pub fn attachment_chip(path: &RelPath) -> String {
        format!("{}/{path}", crate::context::attachments::PREFIX)
    }

    /// The person changed these paths outside the frames (the desktop
    /// app's import of dropped files): never the direct agent's alone,
    /// even while one of its tools runs.
    pub fn person_changed(&self, project: &ProjectId, paths: &[RelPath]) {
        self.changed_by_person(project, paths);
    }

    /// The person changed these paths: never the direct agent's alone.
    fn changed_by_person<'a>(
        &self,
        project: &ProjectId,
        paths: impl IntoIterator<Item = &'a RelPath>,
    ) {
        for path in paths {
            self.inner
                .sessions
                .direct
                .person_saved(project, path.as_str());
        }
    }

    async fn open(&self, request: OpenRequest) -> Result<(), ProtocolError> {
        match request {
            OpenRequest::External {
                project,
                path,
                line,
            } => {
                let (root, path) = (self.root(&project)?, RelPath::parse(&path)?);
                if path.is_root() {
                    return Err(ProtocolError::new(ErrorCode::BadRequest, "name a file"));
                }
                self.inner.opener.open_in_editor(&root, &path, line)
            }
            OpenRequest::Url { url } => {
                check_web_url(&url)?;
                self.inner.opener.open_url(&url)
            }
            OpenRequest::Reveal { project, path } => {
                let (root, path) = (self.root(&project)?, RelPath::parse(&path)?);
                self.inner.opener.reveal(&root, &path)
            }
            OpenRequest::Default { project, path } => {
                let (root, path) = (self.root(&project)?, file_path(&path)?);
                self.inner.opener.open_default(&root, &path)
            }
            OpenRequest::RevealOutside { path } => {
                let (folder, name, _) = self.outside(&path).await?;
                self.inner.opener.reveal(&folder, &name)
            }
            OpenRequest::DefaultOutside { path } => {
                let (folder, name, _) = self.outside(&path).await?;
                self.inner.opener.open_default(&folder, &name)
            }
            OpenRequest::With { project, path, app } => {
                let (root, path) = (self.root(&project)?, file_path(&path)?);
                let app = Path::new(&app);
                if !app.is_absolute() {
                    return Err(ProtocolError::new(
                        ErrorCode::BadRequest,
                        "name the app by its full path",
                    ));
                }
                self.inner.opener.open_with(&root, &path, app)
            }
        }
    }
}

/// `raw` as a project path that names a file, not the project folder.
fn file_path(raw: &str) -> Result<RelPath, ProtocolError> {
    let path = RelPath::parse(raw)?;
    if path.is_root() {
        return Err(ProtocolError::new(ErrorCode::BadRequest, "name a file"));
    }
    Ok(path)
}

/// Refuses `to` inside the folder `from`, also with other letter case: on a
/// case-insensitive drive it is the same folder, and elsewhere refusing
/// `src` to `SRC/x` costs little.
fn not_into_itself(from: &RelPath, to: &RelPath) -> Result<(), ProtocolError> {
    let (from, to) = (from.as_str().to_lowercase(), to.as_str().to_lowercase());
    if to.starts_with(&format!("{from}/")) {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "cannot put a folder inside itself",
        ));
    }
    Ok(())
}

/// A path the person may create, move, copy or trash: not the project root
/// and nothing in a `.git` folder, which belongs to git.
fn editable(raw: &str) -> Result<RelPath, ProtocolError> {
    let path = RelPath::parse(raw)?;
    if path.is_root() {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "name a file or folder",
        ));
    }
    if path
        .as_str()
        .split('/')
        .any(|segment| segment.eq_ignore_ascii_case(".git"))
    {
        return Err(ProtocolError::new(
            ErrorCode::Forbidden,
            format!("{path} is inside .git"),
        ));
    }
    Ok(path)
}

/// Only web pages may leave the IDE: no `file:`, `javascript:` or custom
/// schemes that could start other programs, and nothing a system handler
/// could read as an option or a second argument.
pub(crate) fn check_web_url(url: &str) -> Result<(), ProtocolError> {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    let has_host = ["http://", "https://"]
        .iter()
        .find_map(|scheme| lower.starts_with(scheme).then(|| &url[scheme.len()..]))
        .is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'));
    if has_host && !url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        Ok(())
    } else {
        Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "only http:// and https:// URLs can be opened",
        ))
    }
}

/// Normalizes every path in `patch`, rejecting any that leaves the project.
fn checked_patch(patch: ProjectStatePatch) -> Result<ProjectStatePatch, ProtocolError> {
    let norm = |p: String| RelPath::parse(&p).map(|p| p.to_string());
    let all = |paths: Vec<String>| paths.into_iter().map(norm).collect::<Result<_, _>>();
    Ok(ProjectStatePatch {
        open_files: patch.open_files.map(all).transpose()?,
        active_file: patch
            .active_file
            .map(|file| file.map(norm).transpose())
            .transpose()?,
        expanded_dirs: patch.expanded_dirs.map(all).transpose()?,
        pinned_files: patch.pinned_files.map(all).transpose()?,
        second_group: patch
            .second_group
            .map(|group| {
                Ok::<_, ProtocolError>(EditorGroup {
                    open_files: all(group.open_files)?,
                    active_file: group.active_file.map(norm).transpose()?,
                    pinned_files: all(group.pinned_files)?,
                })
            })
            .transpose()?,
    })
}

mod outside;
#[cfg(test)]
mod tests;

/// A new project's folder name, as typed: one plain name that means the same
/// on every system. No separators, no hidden or reserved names, nothing a
/// shell or Windows reads specially. Spaces around it are dropped.
fn new_folder_name(name: &str) -> Result<String, ProtocolError> {
    let name = name.trim();
    let bad = |why: &str| Err(ProtocolError::new(ErrorCode::BadRequest, why.to_owned()));
    if name.is_empty() {
        return bad("Give the project a name.");
    }
    // Systems cap a name at 255 bytes; 100 characters may be more.
    if name.chars().count() > 100 || name.len() > 255 {
        return bad("Use a shorter name.");
    }
    if name.starts_with('.') || name.ends_with('.') {
        return bad("A name cannot start or end with a dot.");
    }
    if name.chars().any(|c| {
        c.is_control()
            // Invisible marks and text-direction overrides: a name must read as it is.
            || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
            || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
    }) {
        return bad("A name cannot hold / \\ : * ? \" < > |, control or invisible characters.");
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    if reserved {
        return bad("Windows keeps that name for itself; choose another.");
    }
    Ok(name.to_owned())
}
