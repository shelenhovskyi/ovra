//! The iOS Simulator in the side panel (`simulator.*`, ADR 0023): the
//! service finds and drives simulators; the core adds whether a project
//! looks like a mobile app and checks every input.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use crate::Core;
use crate::path::RelPath;
use crate::protocol::agents::SessionMode;
use crate::protocol::fs::{DirEntry, EntryKind};
use crate::protocol::projects::ProjectId;
use crate::protocol::simulator::{
    DeviceId, SCREEN_SPAN, SimFound, SimInput, SimScreen, SimulatorRequest, SimulatorResponse,
    SimulatorStatus,
};
use crate::protocol::{ErrorCode, OkResponse, ProtocolError, Response};
use crate::services::ToolCaller;

/// The size in pixels of the screenshot an agent last took of each
/// device: its taps are in those pixels.
#[derive(Debug, Default)]
pub(crate) struct State {
    shots: Mutex<HashMap<DeviceId, (u32, u32)>>,
}

/// Where an agent taps or swipes, in pixels of its latest screenshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentInput {
    Tap { x: u32, y: u32 },
    Swipe { from: (u32, u32), to: (u32, u32) },
    Text(String),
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
            let mobile = match project {
                // Only worth a look where a simulator could run.
                Some(project) if found.available => is_mobile(core, &project).await?,
                _ => false,
            };
            Ok(Response::Simulator(SimulatorResponse::Status(
                SimulatorStatus { found, mobile },
            )))
        }
        SimulatorRequest::Boot { device } => {
            service.boot(&device).await?;
            Ok(Response::Ok(OkResponse::Ok))
        }
        SimulatorRequest::Shutdown { device } => {
            service.shutdown(&device).await?;
            Ok(Response::Ok(OkResponse::Ok))
        }
        SimulatorRequest::Screen { device } => service
            .screen(&device)
            .await
            .map(|screen| Response::Simulator(SimulatorResponse::Screen(screen))),
        SimulatorRequest::Input { device, input } => {
            input.check()?;
            service.input(&device, &input).await?;
            Ok(Response::Ok(OkResponse::Ok))
        }
    }
}

async fn is_mobile(core: &Core, project: &ProjectId) -> Result<bool, ProtocolError> {
    let root = core.root(project)?;
    Ok(core
        .fs_service()
        .list_dir(root, RelPath::root())
        .await
        .is_ok_and(|listing| looks_mobile(&listing.entries)))
}

/// An Xcode project or workspace, a Flutter app (`pubspec.yaml`) or a React
/// Native or Expo app's `ios` folder at the project's top.
pub(crate) fn looks_mobile(entries: &[DirEntry]) -> bool {
    entries.iter().any(|e| {
        let dir = e.kind == EntryKind::Dir;
        (dir && (e.name.ends_with(".xcodeproj")
            || e.name.ends_with(".xcworkspace")
            || e.name == "ios"))
            || (!dir && e.name == "pubspec.yaml")
    })
}

/// The `simulator_*` IDE tools (ADR 0023, amended): an agent of a project
/// that looks like a mobile app sees and drives the simulators on this
/// computer. A research session only looks.
impl Core {
    /// `simulator_list`.
    pub async fn simulator_list(&self, caller: &ToolCaller) -> Result<SimFound, ProtocolError> {
        agent_may(self, caller, false).await
    }

    /// `simulator_boot`.
    pub async fn simulator_boot(
        &self,
        caller: &ToolCaller,
        device: &DeviceId,
    ) -> Result<(), ProtocolError> {
        agent_may(self, caller, true).await?;
        self.simulators().boot(device).await
    }

    /// `simulator_screenshot`; later taps are in its pixels.
    pub async fn simulator_screenshot(
        &self,
        caller: &ToolCaller,
        device: &DeviceId,
    ) -> Result<SimScreen, ProtocolError> {
        agent_may(self, caller, false).await?;
        let screen = self.simulators().screen(device).await?;
        self.simulator_state()
            .shots
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(device.clone(), (screen.width, screen.height));
        Ok(screen)
    }

    /// `simulator_tap`, `simulator_swipe`, `simulator_type` and
    /// `simulator_home`.
    pub async fn simulator_input(
        &self,
        caller: &ToolCaller,
        device: &DeviceId,
        input: AgentInput,
    ) -> Result<(), ProtocolError> {
        agent_may(self, caller, true).await?;
        let input = match input {
            AgentInput::Text(text) => SimInput::Text { text },
            AgentInput::Home => SimInput::Home,
            AgentInput::Tap { x, y } => {
                let (x, y) = self.on_screen(device, (x, y))?;
                SimInput::Tap { x, y }
            }
            AgentInput::Swipe { from, to } => {
                let (from_x, from_y) = self.on_screen(device, from)?;
                let (to_x, to_y) = self.on_screen(device, to)?;
                SimInput::Swipe {
                    from_x,
                    from_y,
                    to_x,
                    to_y,
                }
            }
        };
        input.check()?;
        self.simulators().input(device, &input).await
    }

    /// A pixel of the agent's latest screenshot of `device` in
    /// ten-thousandths of the screen.
    fn on_screen(
        &self,
        device: &DeviceId,
        (x, y): (u32, u32),
    ) -> Result<(u16, u16), ProtocolError> {
        let shots = self
            .simulator_state()
            .shots
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (width, height) = shots.get(device).copied().ok_or_else(|| {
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

/// What the agent may find: only in a project that looks like a mobile
/// app, on a computer with simulators; `acts` (boot, input) not in a
/// research session.
async fn agent_may(
    core: &Core,
    caller: &ToolCaller,
    acts: bool,
) -> Result<SimFound, ProtocolError> {
    if acts {
        let research = core
            .sessions()
            .find(&caller.session, |s| s.info().mode == SessionMode::Research)?;
        if research {
            return Err(ProtocolError::new(
                ErrorCode::Forbidden,
                "a research session only looks at the simulator",
            ));
        }
    }
    let found = core.simulators().find().await?;
    if !found.available {
        return Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "this computer has no iOS Simulator (a Mac with Xcode)",
        ));
    }
    if !is_mobile(core, &caller.project).await? {
        return Err(ProtocolError::new(
            ErrorCode::Forbidden,
            "the simulator is for projects that are mobile apps (an Xcode project, ios/ or pubspec.yaml at the top)",
        ));
    }
    Ok(found)
}

#[cfg(test)]
mod tests;
