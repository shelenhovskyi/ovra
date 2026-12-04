//! The iOS Simulator in the side panel (`simulator.*`, ADR 0023): the
//! service finds and drives simulators; the core adds whether a project
//! looks like a mobile app, which simulators a project's agents may use
//! (those started or shared in its Simulator tab, or booted by its agents),
//! and checks every input.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::Core;
use crate::agents::{AgentHost, ToolRequest};
use crate::path::RelPath;
use crate::protocol::agents::{SessionId, SessionMode, ToolCall};
use crate::protocol::fs::{DirEntry, EntryKind};
use crate::protocol::permissions::Decision;
use crate::protocol::projects::ProjectId;
use crate::protocol::secrets::SecretInfo;
use crate::protocol::simulator::{
    DeviceId, SCREEN_SPAN, SimFound, SimInput, SimKey, SimScreen, SimulatorRequest,
    SimulatorResponse, SimulatorStatus,
};
use crate::protocol::terminals::TerminalsResponse;
use crate::protocol::{ErrorCode, OkResponse, ProtocolError, Response};
use crate::services::ToolCaller;

/// The question a sandboxed session asks before its build runs.
pub(crate) const RUN_BUILD: &str = "RunBuild";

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
}

impl State {
    fn shared(&self) -> MutexGuard<'_, HashMap<DeviceId, ProjectId>> {
        self.shared.lock().unwrap_or_else(PoisonError::into_inner)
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

    /// Gives `device` to `project`'s agents, in place of any other it had,
    /// or with `None` to nobody's.
    fn share(&self, device: &DeviceId, project: Option<&ProjectId>) {
        let mut shared = self.shared();
        match project {
            Some(project) => {
                shared.retain(|_, p| p != project);
                shared.insert(device.clone(), project.clone());
            }
            None => {
                shared.remove(device);
            }
        }
    }

    /// Forgets every shared simulator that no longer runs: one shut down
    /// elsewhere and started again (from Xcode, for another project) is
    /// nobody's.
    fn forget_stopped(&self, found: &SimFound) {
        self.shared()
            .retain(|device, _| found.devices.iter().any(|d| &d.id == device && d.booted));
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
    Tap { x: u32, y: u32 },
    Swipe { from: (u32, u32), to: (u32, u32) },
    Text(String),
    Key { key: SimKey, times: u8 },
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
            let (mobile, shared) = match project {
                // Only worth a look where a simulator could run.
                Some(project) if found.available => (
                    is_mobile(core, &project).await?,
                    core.simulator_state().shared_with(&project),
                ),
                _ => (false, Vec::new()),
            };
            Ok(Response::Simulator(SimulatorResponse::Status(
                SimulatorStatus {
                    found,
                    mobile,
                    shared,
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
            }
            Ok(Response::Ok(OkResponse::Ok))
        }
        SimulatorRequest::Shutdown { device } => {
            service.shutdown(&device).await?;
            core.simulator_state().share(&device, None);
            Ok(Response::Ok(OkResponse::Ok))
        }
        SimulatorRequest::Screen { device } => service
            .screen(&device)
            .await
            .map(|screen| Response::Simulator(SimulatorResponse::Screen(screen))),
        SimulatorRequest::Window { device } => {
            service.window(&device).await?;
            Ok(Response::Ok(OkResponse::Ok))
        }
        SimulatorRequest::InstallAxe { project, size } => {
            let root = core.root(&project)?;
            let command = service.install_axe(root)?;
            let id = core
                .terminal_service()
                .open_command(command, size, core.sink())?;
            Ok(Response::Terminals(TerminalsResponse::Opened { id }))
        }
        SimulatorRequest::Input { device, input } => {
            input.check()?;
            service.input(&device, &input).await?;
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

/// The `simulator_*` IDE tools (ADR 0023): a worker of a project that looks
/// like a mobile app sees and drives the simulators its project started or
/// shared, one booted at a time. A research session only looks.
impl Core {
    /// `simulator_list`.
    pub async fn simulator_list(&self, caller: &ToolCaller) -> Result<SimFound, ProtocolError> {
        agent_may(self, caller, false).await
    }

    /// `simulator_boot`: the project's agents may use the simulator after.
    /// Refused while another of the project's simulators runs, and for one
    /// running that is not the project's.
    pub async fn simulator_boot(
        &self,
        caller: &ToolCaller,
        device: &DeviceId,
    ) -> Result<(), ProtocolError> {
        let _one = self.simulator_state().booting.lock().await;
        let found = agent_may(self, caller, true).await?;
        let ours = self.simulator_state().shared_with(&caller.project);
        let other = found
            .devices
            .iter()
            .find(|d| d.booted && &d.id != device && ours.contains(&d.id));
        if let Some(other) = other {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                format!(
                    "one simulator at a time: {} ({}) runs already",
                    other.name,
                    other.id.as_str()
                ),
            ));
        }
        let running = found.devices.iter().any(|d| &d.id == device && d.booted);
        if running && !ours.contains(device) {
            return Err(not_shared());
        }
        self.simulators().boot(device).await?;
        self.simulator_state().share(device, Some(&caller.project));
        Ok(())
    }

    /// `simulator_screenshot`; the caller's later taps are in its pixels.
    pub async fn simulator_screenshot(
        &self,
        caller: &ToolCaller,
        device: &DeviceId,
    ) -> Result<SimScreen, ProtocolError> {
        agent_may(self, caller, false).await?;
        self.shared_with_caller(caller, device)?;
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
        agent_may(self, caller, true).await?;
        self.shared_with_caller(caller, device)?;
        let input = match input {
            AgentInput::Text(text) => SimInput::Text { text },
            AgentInput::Key { key, times } => SimInput::Key { key, times },
            AgentInput::Home => SimInput::Home,
            AgentInput::Tap { x, y } => {
                let (x, y) = self.on_screen(caller, device, (x, y))?;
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
        agent_may(self, caller, true).await?;
        self.shared_with_caller(caller, device)?;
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
        self.may_run_build(caller).await?;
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
        agent_may(self, caller, true).await?;
        self.shared_with_caller(caller, device)?;
        if !bundle_id(bundle) {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "a bundle id is letters, digits, dots and dashes, such as com.example.app",
            ));
        }
        self.may_run_build(caller).await?;
        let acting = self.simulator_state().acting(device);
        let _acting = acting.lock().await;
        self.simulators().launch(device, bundle).await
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
        agent_may(self, caller, true).await?;
        self.shared_with_caller(caller, device)?;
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
    /// already.
    async fn may_run_build(&self, caller: &ToolCaller) -> Result<(), ProtocolError> {
        // Any sandbox, an open network too; and one not reported yet.
        let sandboxed = self.sessions().find(&caller.session, |s| {
            let info = s.info();
            info.sandbox.is_some() || !info.sandbox_reported
        })?;
        let state = self.simulator_state();
        // Two first calls at once ask once.
        let gate = state
            .run_gates
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(caller.session.clone())
            .or_default()
            .clone();
        let _gate = gate.lock().await;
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

    /// Refuses a simulator not started or shared for the caller's project.
    fn shared_with_caller(
        &self,
        caller: &ToolCaller,
        device: &DeviceId,
    ) -> Result<(), ProtocolError> {
        if self
            .simulator_state()
            .shared_with(&caller.project)
            .contains(device)
        {
            Ok(())
        } else {
            Err(not_shared())
        }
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

fn not_shared() -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Forbidden,
        "this simulator is not this project's: start one with simulator_boot, or ask the person to share it in the Simulator tab",
    )
}

/// A bundle id as Info.plist has it: 1 to 255 letters, digits, dots and
/// dashes, starting with a letter or digit, so it never reads as an option.
fn bundle_id(id: &str) -> bool {
    id.len() <= 255
        && id.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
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

#[cfg(test)]
mod tests;
