//! The iOS Simulator in the side panel (`simulator.*`, ADR 0023): the
//! service finds and drives simulators; the core adds whether a project
//! looks like a mobile app, which simulators a project's agents may use
//! (those started or shared in its Simulator tab, booted by its agents, or
//! running ones the person let them use when they asked), and checks every
//! input.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::Core;
use crate::agents::{AgentHost, ToolRequest};
use crate::path::RelPath;
use crate::protocol::agents::{Agreed, AgreedTool, SessionId, SessionMode, ToolCall};
use crate::protocol::fs::{DirEntry, EntryKind};
use crate::protocol::permissions::Decision;
use crate::protocol::policy::AccessLevel;
use crate::protocol::projects::ProjectId;
use crate::protocol::secrets::SecretInfo;
use crate::protocol::simulator::{
    DeviceId, SCREEN_SPAN, SimDevice, SimFound, SimHeld, SimInput, SimKey, SimScreen, SimUse,
    SimulatorRequest, SimulatorResponse, SimulatorStatus, bundle_id,
};
use crate::protocol::{ErrorCode, OkResponse, ProtocolError, Response};
use crate::services::ToolCaller;

/// The question a sandboxed session asks before its build runs.
pub(crate) const RUN_BUILD: &str = "RunBuild";
/// The question an agent asks before it uses a running simulator that is
/// not its project's.
pub(crate) const USE_SIMULATOR: &str = "UseSimulator";

#[derive(Debug, Default)]
pub(crate) struct State {
    /// The project each simulator was started or shared for: only that
    /// project's agents reach it.
    shared: Mutex<HashMap<DeviceId, ProjectId>>,
    /// The size in pixels of the screenshot each agent last took of each
    /// device: its taps are in those pixels.
    shots: Mutex<HashMap<(SessionId, DeviceId), (u32, u32)>>,
    /// Held across an agent's check, boot and share, so two workers of a
    /// project cannot both start one.
    booting: tokio::sync::Mutex<()>,
    /// Held across each act on a device (input, install, launch, a
    /// password), so a tap never lands between a password field's check
    /// and the typing.
    acting: Mutex<HashMap<DeviceId, Arc<tokio::sync::Mutex<()>>>>,
    /// Sandboxed sessions the person allowed to run their build in the
    /// simulator, outside the sandbox (once a session).
    may_run: Mutex<HashSet<SessionId>>,
    /// Held while a session's question about running its build waits.
    run_gates: Mutex<HashMap<SessionId, Arc<tokio::sync::Mutex<()>>>>,
    /// The simulators each project's agents booted: only they may shut
    /// them down.
    agents_booted: Mutex<HashMap<DeviceId, ProjectId>>,
    /// Held while the person is asked about a running simulator, so two
    /// agents wanting it ask once.
    use_gates: Mutex<HashMap<DeviceId, Arc<tokio::sync::Mutex<()>>>>,
    /// Running simulators the person did not let a session use: it is not
    /// asked again.
    refused: Mutex<HashSet<(SessionId, DeviceId)>>,
    /// Devices Instruments records now: one recording at a time.
    profiling: Mutex<HashSet<DeviceId>>,
    /// Devices whose log lines go into task logs.
    following: Mutex<follow::Followed>,
    /// Counts streams started, to tell them apart.
    streams: std::sync::atomic::AtomicU64,
    /// When each simulator was last used, by an agent or the tab.
    last_used: Mutex<HashMap<DeviceId, tokio::time::Instant>>,
    /// Simulators agents started that are looked at for idleness.
    watched: Mutex<HashSet<DeviceId>>,
    /// Who used each running simulator (a project's tab, with no session,
    /// or its session), the latest last: the tab shows the open task's.
    uses: Mutex<Vec<Used>>,
    /// Apps whose data was copied before a session's first launch of them
    /// on a device: once a run.
    saved_for: Mutex<HashSet<(SessionId, DeviceId, String)>>,
}

/// A simulator a project's tab or session used.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Used {
    project: ProjectId,
    session: Option<SessionId>,
    device: DeviceId,
}

impl State {
    fn shared(&self) -> MutexGuard<'_, HashMap<DeviceId, ProjectId>> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn last_used(&self) -> MutexGuard<'_, HashMap<DeviceId, tokio::time::Instant>> {
        self.last_used
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn watched(&self) -> MutexGuard<'_, HashSet<DeviceId>> {
        self.watched.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The lock of acts on `device`.
    fn acting(&self, device: &DeviceId) -> Arc<tokio::sync::Mutex<()>> {
        self.acting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(device.clone())
            .or_default()
            .clone()
    }

    fn shots(&self) -> MutexGuard<'_, HashMap<(SessionId, DeviceId), (u32, u32)>> {
        self.shots.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Gives `device` to `project`'s agents, besides the others it has, or
    /// with `None` to nobody's.
    fn share(&self, device: &DeviceId, project: Option<&ProjectId>) {
        let mut shared = self.shared();
        match project {
            Some(project) => {
                shared.insert(device.clone(), project.clone());
                drop(shared);
                // Given to another project, it is no longer the booting
                // project's agents' to shut down.
                self.agents_booted()
                    .retain(|d, p| d != device || p == project);
            }
            None => {
                shared.remove(device);
            }
        }
    }

    /// Gives `device` to `project`'s agents unless a project holds it
    /// already, in one look.
    fn share_if_nobodys(&self, device: &DeviceId, project: &ProjectId) {
        let mut shared = self.shared();
        if shared.contains_key(device) {
            return;
        }
        shared.insert(device.clone(), project.clone());
        drop(shared);
        self.agents_booted()
            .retain(|d, p| d != device || p == project);
    }

    fn generation(&self) -> u64 {
        self.streams
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    }

    fn agents_booted(&self) -> MutexGuard<'_, HashMap<DeviceId, ProjectId>> {
        self.agents_booted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn uses(&self) -> MutexGuard<'_, Vec<Used>> {
        self.uses.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes that `project`'s tab (no session) or `session` uses `device`
    /// now.
    fn used(&self, device: &DeviceId, project: &ProjectId, session: Option<&SessionId>) {
        let used = Used {
            project: project.clone(),
            session: session.cloned(),
            device: device.clone(),
        };
        let mut uses = self.uses();
        uses.retain(|u| u != &used);
        uses.push(used);
    }

    /// The simulators `project`'s tab and sessions used, the latest first.
    fn uses_of(&self, project: &ProjectId) -> Vec<SimUse> {
        self.uses()
            .iter()
            .rev()
            .filter(|u| &u.project == project)
            .map(|u| SimUse {
                device: u.device.clone(),
                session: u.session.clone(),
            })
            .collect()
    }

    /// Simulators held by a project other than `project`.
    fn held_elsewhere(&self, project: &ProjectId) -> Vec<SimHeld> {
        let mut held: Vec<SimHeld> = self
            .shared()
            .iter()
            .filter(|(_, p)| *p != project)
            .map(|(d, p)| SimHeld {
                device: d.clone(),
                project: p.clone(),
            })
            .collect();
        held.sort_by(|a, b| a.device.as_str().cmp(b.device.as_str()));
        held
    }

    fn refused(&self) -> MutexGuard<'_, HashSet<(SessionId, DeviceId)>> {
        self.refused.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Forgets every shared simulator that no longer runs: one shut down
    /// elsewhere and started again (from Xcode, for another project) is
    /// nobody's.
    fn forget_stopped(&self, found: &SimFound) {
        let running = |device: &DeviceId| found.devices.iter().any(|d| &d.id == device && d.booted);
        self.shared().retain(|device, _| running(device));
        self.agents_booted().retain(|device, _| running(device));
        self.uses().retain(|u| running(&u.device));
    }

    fn shared_with(&self, project: &ProjectId) -> Vec<DeviceId> {
        let mut devices: Vec<DeviceId> = self
            .shared()
            .iter()
            .filter(|(_, p)| *p == project)
            .map(|(d, _)| d.clone())
            .collect();
        devices.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        devices
    }
}

/// Where an agent taps or swipes, in pixels of its latest screenshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentInput {
    /// `expect`: the label of the control the agent means to press, which
    /// a control that deletes must have (`crate::destructive`).
    Tap {
        x: u32,
        y: u32,
        expect: Option<String>,
    },
    Swipe {
        from: (u32, u32),
        to: (u32, u32),
    },
    Text(String),
    Key {
        key: SimKey,
        times: u8,
    },
    Home,
}

pub(crate) async fn handle(
    core: &Core,
    request: SimulatorRequest,
) -> Result<Response, ProtocolError> {
    let service = core.simulators();
    match request {
        SimulatorRequest::Status { project } => {
            let found = service.find().await?;
            core.simulator_state().forget_stopped(&found);
            let state = core.simulator_state();
            let (mobile, shared, xcode_tools_on, uses, elsewhere) = match project {
                // Only worth a look where a simulator could run.
                Some(project) if found.available => (
                    is_mobile(core, &project).await?,
                    state.shared_with(&project),
                    found.xcode_tools && xcode::on(core, &project).await,
                    state.uses_of(&project),
                    state.held_elsewhere(&project),
                ),
                _ => (false, Vec::new(), false, Vec::new(), Vec::new()),
            };
            Ok(Response::Simulator(SimulatorResponse::Status(
                SimulatorStatus {
                    found,
                    mobile,
                    shared,
                    xcode_tools_on,
                    uses,
                    elsewhere,
                },
            )))
        }
        SimulatorRequest::Boot { device, project } => {
            if let Some(project) = &project {
                core.root(project)?;
            }
            service.boot(&device).await?;
            if let Some(project) = &project {
                core.simulator_state().share(&device, Some(project));
                core.follow_device(&device, project, None);
            }
            Ok(Response::Ok(OkResponse::Ok))
        }
        SimulatorRequest::Shutdown { device } => {
            service.shutdown(&device).await?;
            core.unfollow_device(&device);
            core.simulator_state().share(&device, None);
            core.simulator_state().agents_booted().remove(&device);
            Ok(Response::Ok(OkResponse::Ok))
        }
        SimulatorRequest::Frame { device, after } => {
            idle::touch(core, &device);
            service
                .frame(&device, after)
                .await
                .map(|frame| Response::Simulator(SimulatorResponse::Frame(frame)))
        }
        SimulatorRequest::Window { device } => {
            service.window(&device).await?;
            Ok(Response::Ok(OkResponse::Ok))
        }
        SimulatorRequest::InstallAxe {} => {
            service.install_axe().await?;
            Ok(Response::Ok(OkResponse::Ok))
        }
        SimulatorRequest::Input { device, input } => {
            input.check()?;
            service.input(&device, &input).await?;
            Ok(Response::Ok(OkResponse::Ok))
        }
        SimulatorRequest::UseXcodeTools { project, on } => {
            xcode::use_tools(core, &project, on).await?;
            Ok(Response::Ok(OkResponse::Ok))
        }
        SimulatorRequest::Crashes { device, seconds } => look::crashes(core, &device, seconds)
            .await
            .map(|crashes| Response::Simulator(SimulatorResponse::Crashes(crashes))),
        SimulatorRequest::Saved { device } => saved::list(core, &device)
            .await
            .map(|saved| Response::Simulator(SimulatorResponse::Saved(saved))),
        SimulatorRequest::Restore { device, bundle, id } => {
            saved::restore(core, &device, &bundle, &id).await?;
            Ok(Response::Ok(OkResponse::Ok))
        }
    }
}

/// How deep under the project's top a mobile app may sit (`Equip/` holding
/// `Equip.xcodeproj`, `apps/mobile/` holding `pubspec.yaml`).
const MOBILE_DEPTH: usize = 2;
/// Folders listed at most while looking, so a huge project stays quick.
const MOBILE_LISTINGS: usize = 64;

async fn is_mobile(core: &Core, project: &ProjectId) -> Result<bool, ProtocolError> {
    let root = core.root(project)?;
    let fs = core.fs_service();
    let mut level = vec![RelPath::root()];
    let mut listed = 0;
    for depth in 0..=MOBILE_DEPTH {
        let mut next = Vec::new();
        for dir in level {
            if listed == MOBILE_LISTINGS {
                return Ok(false);
            }
            listed += 1;
            let Ok(listing) = fs.list_dir(root.clone(), dir.clone()).await else {
                continue;
            };
            if looks_mobile(&listing.entries) {
                return Ok(true);
            }
            if depth < MOBILE_DEPTH {
                next.extend(
                    listing
                        .entries
                        .iter()
                        .filter(|e| worth_looking_in(e))
                        .filter_map(|e| dir.join(&e.name).ok()),
                );
            }
        }
        level = next;
    }
    Ok(false)
}

/// A folder that may hold the app: not hidden, not ignored, not a
/// dependency or build folder.
fn worth_looking_in(e: &DirEntry) -> bool {
    e.kind == EntryKind::Dir
        && !e.ignored
        && !e.name.starts_with('.')
        && !matches!(
            e.name.as_str(),
            "node_modules" | "Pods" | "build" | "DerivedData" | "target" | "vendor"
        )
}

/// An Xcode project or workspace, a Flutter app (`pubspec.yaml`) or a React
/// Native or Expo app's `ios` folder, at the project's top or a folder or
/// two below it.
pub(crate) fn looks_mobile(entries: &[DirEntry]) -> bool {
    entries.iter().any(|e| {
        let dir = e.kind == EntryKind::Dir;
        (dir && (e.name.ends_with(".xcodeproj")
            || e.name.ends_with(".xcworkspace")
            || e.name == "ios"))
            || (!dir && e.name == "pubspec.yaml")
    })
}

/// Whose a simulator is, as an agent's `simulator_list` says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimOwner {
    /// Not running: `simulator_boot` starts it for the caller's project.
    Free,
    /// Started or shared in the caller's project's Simulator tab, or let
    /// use by the person.
    ThisProject,
    /// Booted by the caller's project's agents: `simulator_shutdown` stops it.
    ThisProjectsAgents,
    /// Running for the person or another project: using it asks the person.
    SomeoneElse,
}

impl SimOwner {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::ThisProject => "this_project",
            Self::ThisProjectsAgents => "this_projects_agents",
            Self::SomeoneElse => "someone_else",
        }
    }
}

/// What `simulator_list` shows an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentSimulators {
    pub devices: Vec<(SimDevice, SimOwner)>,
    /// Whether taps and typing work (AXe installed).
    pub touch: bool,
}

/// The `simulator_*` IDE tools (ADR 0023): a worker of a project that looks
/// like a mobile app boots simulators of its own, uses those its project
/// started or shared, and asks the person before it uses another running
/// one. A research session only looks.
impl Core {
    /// `simulator_list`, with whose each simulator is.
    pub async fn simulator_list(
        &self,
        caller: &ToolCaller,
    ) -> Result<AgentSimulators, ProtocolError> {
        let found = agent_may(self, caller, false).await?;
        let state = self.simulator_state();
        let ours = state.shared_with(&caller.project);
        let booted = state.agents_booted().clone();
        let devices = found
            .devices
            .into_iter()
            .map(|d| {
                let owner = if !d.booted {
                    SimOwner::Free
                } else if !ours.contains(&d.id) {
                    SimOwner::SomeoneElse
                } else if booted.get(&d.id) == Some(&caller.project) {
                    SimOwner::ThisProjectsAgents
                } else {
                    SimOwner::ThisProject
                };
                (d, owner)
            })
            .collect();
        Ok(AgentSimulators {
            devices,
            touch: found.touch,
        })
    }

    /// `simulator_boot`: starts a simulator for the project's agents, while
    /// others run too. One running already is the project's if the person
    /// lets the caller use it.
    pub async fn simulator_boot(
        &self,
        caller: &ToolCaller,
        device: &DeviceId,
    ) -> Result<(), ProtocolError> {
        let found = agent_may(self, caller, true).await?;
        let listed = listed(&found, device)?;
        if listed.booted {
            return self.ask_to_use(caller, listed).await;
        }
        let state = self.simulator_state();
        // Two workers starting one at once start it once.
        let one = state.booting.lock().await;
        let found = self.simulators().find().await?;
        if listed_running(&found, device) {
            drop(one);
            return self.ask_to_use(caller, listed).await;
        }
        // A simulator place, as a boot from the shell takes
        // (`docs/specs/computer-limits.md`).
        let call = format!("simulator_boot {}", device.as_str());
        crate::places::take(
            self,
            &caller.session,
            &caller.project,
            Some(&call),
            "xcrun simctl boot",
        )
        .await
        .map_err(|why| ProtocolError::new(ErrorCode::Conflict, why))?;
        let booted = self.simulators().boot(device).await;
        if booted.is_ok() {
            state.share(device, Some(&caller.project));
            self.follow_device(device, &caller.project, Some(&caller.session));
            idle::agent_booted(self, device, &caller.project);
        }
        crate::places::call_ended(self, &caller.session, Some(&call));
        booted
    }

    /// `simulator_shutdown`: stops a simulator the project's agents booted;
    /// the person's and other projects' run on.
    pub async fn simulator_shutdown(
        &self,
        caller: &ToolCaller,
        device: &DeviceId,
    ) -> Result<(), ProtocolError> {
        let found = agent_may(self, caller, true).await?;
        let listed = listed(&found, device)?;
        if !listed.booted {
            return Ok(());
        }
        let state = self.simulator_state();
        let booted_by_us = state.agents_booted().get(device) == Some(&caller.project);
        let ours = state.shared().get(device) == Some(&caller.project);
        if !(booted_by_us && ours) {
            return Err(ProtocolError::new(
                ErrorCode::Forbidden,
                format!(
                    "{} was not started by this project's agents: leave it running, the person stops it",
                    listed.name
                ),
            ));
        }
        let acting = state.acting(device);
        let _acting = acting.lock().await;
        self.simulators().shutdown(device).await?;
        self.unfollow_device(device);
        state.share(device, None);
        state.agents_booted().remove(device);
        idle::stopped(self, device);
        Ok(())
    }

    /// `simulator_screenshot`; the caller's later taps are in its pixels.
    pub async fn simulator_screenshot(
        &self,
        caller: &ToolCaller,
        device: &DeviceId,
    ) -> Result<SimScreen, ProtocolError> {
        let found = agent_may(self, caller, false).await?;
        self.may_use(caller, &found, device).await?;
        let screen = self.simulators().screen(device).await?;
        self.simulator_state().shots().insert(
            (caller.session.clone(), device.clone()),
            (screen.width, screen.height),
        );
        Ok(screen)
    }

    /// `simulator_tap`, `simulator_swipe`, `simulator_type`,
    /// `simulator_key` and `simulator_home`.
    pub async fn simulator_input(
        &self,
        caller: &ToolCaller,
        device: &DeviceId,
        input: AgentInput,
    ) -> Result<(), ProtocolError> {
        let found = agent_may(self, caller, true).await?;
        self.may_use(caller, &found, device).await?;
        // A tap's `expect`, checked against what is under it.
        let mut press = None;
        let input = match input {
            AgentInput::Text(text) => SimInput::Text { text },
            AgentInput::Key { key, times } => SimInput::Key { key, times },
            AgentInput::Home => SimInput::Home,
            AgentInput::Tap { x, y, expect } => {
                let (x, y) = self.on_screen(caller, device, (x, y))?;
                press = Some(expect);
                SimInput::Tap { x, y }
            }
            AgentInput::Swipe { from, to } => {
                let (from_x, from_y) = self.on_screen(caller, device, from)?;
                let (to_x, to_y) = self.on_screen(caller, device, to)?;
                SimInput::Swipe {
                    from_x,
                    from_y,
                    to_x,
                    to_y,
                }
            }
        };
        input.check()?;
        let acting = self.simulator_state().acting(device);
        let _acting = acting.lock().await;
        // Read right before the tap, under the device's lock; where the
        // label cannot be read, the tap goes on as before.
        if let (Some(expect), SimInput::Tap { x, y }) = (press, &input)
            && let Ok(label) = self.simulators().label_at(device, (*x, *y)).await
        {
            crate::destructive::check_press(&label, expect.as_deref())?;
        }
        self.simulators().input(device, &input).await
    }

    /// `simulator_install`: the `.app` folder `app`, a path in the caller's
    /// own work dir, onto the project's running simulator. Nothing outside
    /// the work dir: the build the agent made, not another app of the Mac.
    pub async fn simulator_install(
        &self,
        caller: &ToolCaller,
        device: &DeviceId,
        app: &str,
    ) -> Result<(), ProtocolError> {
        let found = agent_may(self, caller, true).await?;
        self.may_use(caller, &found, device).await?;
        let rel = RelPath::parse(app)?;
        if !app.ends_with(".app") {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "give the .app folder your build made, such as build/Build/Products/Debug-iphonesimulator/App.app",
            ));
        }
        let cwd = self
            .sessions()
            .find(&caller.session, |s| s.launch().map(|l| l.cwd))?
            .ok_or_else(|| ProtocolError::new(ErrorCode::Conflict, "your work dir is not known"))?;
        // A folder that lists is one inside the work dir (the listing
        // refuses a path that leaves it); the service checks again, with
        // no link on the way, right before it installs.
        self.fs_service().list_dir(cwd.clone(), rel.clone()).await?;
        self.may_run_build(caller, AgreedTool::SimulatorInstall)
            .await?;
        let acting = self.simulator_state().acting(device);
        let _acting = acting.lock().await;
        self.simulators()
            .install(device, &cwd, Path::new(rel.as_str()))
            .await
    }

    /// `simulator_launch`: starts the installed app `bundle` (its bundle
    /// id) on the project's running simulator, a new copy each time.
    pub async fn simulator_launch(
        &self,
        caller: &ToolCaller,
        device: &DeviceId,
        bundle: &str,
    ) -> Result<(), ProtocolError> {
        let found = agent_may(self, caller, true).await?;
        self.may_use(caller, &found, device).await?;
        if !bundle_id(bundle) {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "a bundle id is letters, digits, dots and dashes, such as com.example.app",
            ));
        }
        self.may_run_build(caller, AgreedTool::SimulatorLaunch)
            .await?;
        let acting = self.simulator_state().acting(device);
        let _acting = acting.lock().await;
        self.save_before_run(caller, device, bundle).await;
        self.simulators().launch(device, bundle).await
    }

    /// Quietly copies the app's data before the session's first launch of
    /// it on `device`, so the person can put it back if the run's steps
    /// delete what they should not. Best effort: an app with no data yet
    /// (a first install) has nothing to keep, and is tried again next time.
    async fn save_before_run(&self, caller: &ToolCaller, device: &DeviceId, bundle: &str) {
        let key = (caller.session.clone(), device.clone(), bundle.to_owned());
        let state = self.simulator_state();
        if state
            .saved_for
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&key)
        {
            return;
        }
        if saved::save(self, device, bundle, false).await.is_ok() {
            state
                .saved_for
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(key);
        }
    }

    /// `simulator_type_password`: Ovra types the project's simulator
    /// password `name` (the only one when `None`) into the password field at
    /// pixel `at` of the caller's latest screenshot, once the person allowed
    /// it like a key. The agent never gets the value.
    pub async fn simulator_type_password(
        &self,
        caller: &ToolCaller,
        device: &DeviceId,
        name: Option<&str>,
        at: (u32, u32),
    ) -> Result<(), ProtocolError> {
        let found = agent_may(self, caller, true).await?;
        self.may_use(caller, &found, device).await?;
        let at = self.on_screen(caller, device, at)?;
        let (store, project) = (self.secrets_store(), caller.project.clone());
        let passwords: Vec<SecretInfo> = crate::secrets::blocking(move || store.list(&project))
            .await?
            .into_iter()
            .filter(|s| s.simulator)
            .collect();
        let found = match name {
            Some(name) => passwords.iter().find(|s| s.name == name),
            None if passwords.len() == 1 => passwords.first(),
            None => None,
        };
        let Some(secret) = found.cloned() else {
            let names: Vec<&str> = passwords.iter().map(|s| s.name.as_str()).collect();
            return Err(if names.is_empty() {
                ProtocolError::new(
                    ErrorCode::NotFound,
                    "this project has no simulator password: ask the person to add one in Settings, Access, Keys",
                )
            } else {
                ProtocolError::new(
                    ErrorCode::NotFound,
                    format!(
                        "name one of this project's simulator passwords: {}",
                        names.join(", ")
                    ),
                )
            });
        };
        let host = AgentHost::new(
            caller.session.clone(),
            caller.project.clone(),
            self.sessions().clone(),
            self.sink(),
        );
        if !host.use_key(self, &secret).await {
            return Err(ProtocolError::new(
                ErrorCode::Forbidden,
                format!("the person did not allow typing {}", secret.name),
            ));
        }
        let (store, project) = (self.secrets_store(), caller.project.clone());
        let value = crate::secrets::blocking(move || store.value(&project, &secret.name)).await?;
        let acting = self.simulator_state().acting(device);
        let _acting = acting.lock().await;
        self.simulators().type_password(device, at, &value).await
    }

    /// An app in the simulator runs as the person, outside the sandbox:
    /// a sandboxed session asks the person once before it installs or
    /// launches one (ADR 0023). An unsandboxed one runs as the person
    /// already, and one whose task's agreement names `tool` was let.
    async fn may_run_build(
        &self,
        caller: &ToolCaller,
        tool: AgreedTool,
    ) -> Result<(), ProtocolError> {
        // Any sandbox, an open network too; and one not reported yet.
        let (sandboxed, agreed) = self.sessions().find(&caller.session, |s| {
            let info = s.info();
            let sandboxed = info.sandbox.is_some() || !info.sandbox_reported;
            let agreed = info.agreed.contains(&Agreed::OvraTool { name: tool });
            (sandboxed, agreed)
        })?;
        if sandboxed && agreed {
            let request = ToolRequest {
                name: RUN_BUILD.to_owned(),
                input: serde_json::json!({}),
                call: ToolCall::default(),
                written: None,
            };
            let rule = crate::policy::AGREED_RULE.to_owned();
            let _ = crate::audit::tool_decided(
                self,
                &caller.project,
                Some(&caller.session),
                &request,
                true,
                crate::protocol::audit::DecidedBy::Policy { rule },
                crate::audit::Detail::default(),
            )
            .await;
            return Ok(());
        }
        let state = self.simulator_state();
        // Two first calls at once ask once.
        let gate = state
            .run_gates
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(caller.session.clone())
            .or_default()
            .clone();
        let Some(_gate) = crate::code::lock_gate(&gate, &caller.session).await else {
            return Err(crate::code::needs_the_person());
        };
        let allowed = |state: &State| {
            state
                .may_run
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .contains(&caller.session)
        };
        if !sandboxed || allowed(state) {
            return Ok(());
        }
        let host = AgentHost::new(
            caller.session.clone(),
            caller.project.clone(),
            self.sessions().clone(),
            self.sink(),
        );
        let tool = ToolRequest {
            name: RUN_BUILD.to_owned(),
            input: serde_json::json!({}),
            call: ToolCall::default(),
            written: None,
        };
        let title = "Run this task's build in the simulator, outside the sandbox".to_owned();
        let never = |_: Option<&Path>, _: Option<&_>| None.into();
        let answer = host.ask_person(&tool, Some(title), None, never).await;
        if answer.decision != Decision::Allow {
            return Err(ProtocolError::new(
                ErrorCode::Forbidden,
                "the person did not allow running your build in the simulator",
            ));
        }
        state
            .may_run
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(caller.session.clone());
        Ok(())
    }

    /// Lets the caller use `device` if it runs and is its project's, or once
    /// the person lets it.
    async fn may_use(
        &self,
        caller: &ToolCaller,
        found: &SimFound,
        device: &DeviceId,
    ) -> Result<(), ProtocolError> {
        let listed = listed(found, device)?;
        if !listed.booted {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                format!(
                    "{} is not running: start it with simulator_boot",
                    listed.name
                ),
            ));
        }
        self.ask_to_use(caller, listed).await?;
        idle::touch(self, device);
        Ok(())
    }

    /// A running simulator not the caller's project's: asks the person once
    /// whether the caller may use it, and shares it with the project if so.
    async fn ask_to_use(
        &self,
        caller: &ToolCaller,
        device: &SimDevice,
    ) -> Result<(), ProtocolError> {
        let state = self.simulator_state();
        let ours = |state: &State| state.shared_with(&caller.project).contains(&device.id);
        if ours(state) {
            self.follow_device(&device.id, &caller.project, Some(&caller.session));
            return Ok(());
        }
        // At Auto and above the agent works as the person, as Claude's own
        // auto mode would let it run `simctl` on this simulator: it uses
        // it unasked. One nobody's project holds becomes the caller's
        // project's, as an Allow would make it; one another project holds
        // stays that project's, so its agents keep it too.
        let key = (caller.session.clone(), device.id.clone());
        // The person's Deny stays final for the session, at any level.
        let denied = state.refused().contains(&key);
        if !denied && crate::agents::decides_at(self, &caller.session) >= Some(AccessLevel::Auto) {
            state.share_if_nobodys(&device.id, &caller.project);
            self.follow_device(&device.id, &caller.project, Some(&caller.session));
            return Ok(());
        }
        let gate = state
            .use_gates
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(device.id.clone())
            .or_default()
            .clone();
        let Some(_gate) = crate::code::lock_gate(&gate, &caller.session).await else {
            return Err(crate::code::needs_the_person());
        };
        if ours(state) {
            self.follow_device(&device.id, &caller.project, Some(&caller.session));
            return Ok(());
        }
        let refused = || {
            ProtocolError::new(
                ErrorCode::Forbidden,
                format!(
                    "the person did not let you use {}: start one that is not running with simulator_boot",
                    device.name
                ),
            )
        };
        if state.refused().contains(&key) {
            return Err(refused());
        }
        let host = AgentHost::new(
            caller.session.clone(),
            caller.project.clone(),
            self.sessions().clone(),
            self.sink(),
        );
        let tool = ToolRequest {
            name: USE_SIMULATOR.to_owned(),
            input: serde_json::json!({"device": device.name, "device_id": device.id}),
            call: ToolCall::default(),
            written: None,
        };
        let title = format!("Use the {} simulator that is running", device.name);
        let never = |_: Option<&Path>, _: Option<&_>| None.into();
        let answer = host.ask_person(&tool, Some(title), None, never).await;
        if answer.decision != Decision::Allow {
            // A script's refusal is not the person's answer.
            if !crate::code::from_code(&caller.session) {
                state.refused().insert(key);
            }
            return Err(refused());
        }
        state.share(&device.id, Some(&caller.project));
        self.follow_device(&device.id, &caller.project, Some(&caller.session));
        Ok(())
    }

    /// A pixel of the caller's latest screenshot of `device` in
    /// ten-thousandths of the screen.
    fn on_screen(
        &self,
        caller: &ToolCaller,
        device: &DeviceId,
        (x, y): (u32, u32),
    ) -> Result<(u16, u16), ProtocolError> {
        let key = (caller.session.clone(), device.clone());
        let size = self.simulator_state().shots().get(&key).copied();
        let (width, height) = size.ok_or_else(|| {
            ProtocolError::new(
                ErrorCode::Conflict,
                "take simulator_screenshot of this device first",
            )
        })?;
        let part = |v: u32, span: u32| -> Option<u16> {
            (v <= span && span > 0)
                .then(|| u64::from(v) * u64::from(SCREEN_SPAN) / u64::from(span))
                .and_then(|p| u16::try_from(p).ok())
        };
        part(x, width).zip(part(y, height)).ok_or_else(|| {
            ProtocolError::new(
                ErrorCode::BadRequest,
                format!("x and y are pixels of the screenshot, at most {width} by {height}"),
            )
        })
    }
}

/// The simulator `device` of `found`.
fn listed<'a>(found: &'a SimFound, device: &DeviceId) -> Result<&'a SimDevice, ProtocolError> {
    found
        .devices
        .iter()
        .find(|d| &d.id == device)
        .ok_or_else(|| {
            ProtocolError::new(
                ErrorCode::NotFound,
                "no simulator has this device_id: take one from simulator_list",
            )
        })
}

fn listed_running(found: &SimFound, device: &DeviceId) -> bool {
    found.devices.iter().any(|d| &d.id == device && d.booted)
}

/// What the agent may find: only in a project that looks like a mobile
/// app, on a computer with simulators; `acts` (boot, input) not in a
/// research session.
async fn agent_may(
    core: &Core,
    caller: &ToolCaller,
    acts: bool,
) -> Result<SimFound, ProtocolError> {
    if acts {
        let (research, planning) = core.sessions().find(&caller.session, |s| {
            let info = s.info();
            (info.mode == SessionMode::Research, info.planning)
        })?;
        if research {
            return Err(ProtocolError::new(
                ErrorCode::Forbidden,
                "a research session only looks at the simulator",
            ));
        }
        if planning {
            return Err(ProtocolError::new(
                ErrorCode::Forbidden,
                "Plan first: the person has not approved your plan yet",
            ));
        }
    }
    let found = core.simulators().find().await?;
    core.simulator_state().forget_stopped(&found);
    if !found.available {
        return Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "this computer has no iOS Simulator (a Mac with Xcode)",
        ));
    }
    if !is_mobile(core, &caller.project).await? {
        return Err(ProtocolError::new(
            ErrorCode::Forbidden,
            "the simulator is for projects that are mobile apps (an Xcode project, ios/ or pubspec.yaml at the top or a folder or two below)",
        ));
    }
    Ok(found)
}

mod follow;
pub(crate) mod idle;
pub(crate) mod pool;
pub(crate) use idle::{agents_devices, idle_off, shell_booted};
pub(crate) use pool::{check as pool_check, clean as pool_clean};
pub(crate) use pool::{made, refuse_change};
pub(crate) mod look;
mod profile;
mod saved;
mod xcode;

#[cfg(test)]
mod tests;
