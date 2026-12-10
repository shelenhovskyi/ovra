//! `computer.*`: how much of the computer agents may use, for the whole
//! app, and whether it is under load now (`docs/specs/computer-limits.md`).

use serde::{Deserialize, Serialize};

use super::agents::{AgentLimit, SessionId};
use super::projects::ProjectId;
use super::simulator::DeviceId;
use super::team::Computer;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum ComputerRequest {
    #[serde(rename = "computer.get")]
    Get,
    /// Changes what is given; a number changed alone makes the level
    /// Custom, a level alone drops the person's numbers.
    #[serde(rename = "computer.set")]
    Set(SetLimits),
    #[serde(rename = "computer.load")]
    Load,
    /// Turns off every simulator agents started that no agent uses now.
    #[serde(rename = "computer.idle_devices_off")]
    IdleDevicesOff,
    /// The projects' own simulators, measured now.
    #[serde(rename = "computer.devices")]
    Devices,
    /// Erases one of them (a fresh simulator: sign-ins and apps go).
    #[serde(rename = "computer.clean_device")]
    CleanDevice { device: DeviceId },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum ComputerResponse {
    #[serde(rename = "computer.limits")]
    Limits(Limits),
    #[serde(rename = "computer.load")]
    Load(Load),
    #[serde(rename = "computer.stopped")]
    Stopped { stopped: u32 },
    #[serde(rename = "computer.devices")]
    Devices(Vec<PoolDevice>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum ComputerEvent {
    #[serde(rename = "computer.changed")]
    Changed(Limits),
    /// The load word changed, or what waits did.
    #[serde(rename = "computer.load")]
    Load(Load),
    /// The projects' own simulators were measured or cleaned.
    #[serde(rename = "computer.devices")]
    Devices(Vec<PoolDevice>),
}

/// A simulator a project's agents keep to reuse.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoolDevice {
    pub device: DeviceId,
    pub name: String,
    pub project: ProjectId,
    /// What its data takes on disk, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// When an agent last used it (milliseconds since the epoch).
    pub used_ms: u64,
    /// Over the size, or unused for long: worth cleaning.
    pub grown: bool,
    /// Ovra cleaned it by itself (auto-clean) at this time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cleaned_ms: Option<u64>,
}

/// The limits now, as Settings > Computer shows them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    pub level: Computer,
    /// The person set a number of their own.
    pub custom: bool,
    /// Agents at once, all projects together.
    pub agents: AgentLimit,
    pub builds: AgentLimit,
    /// Simulators and emulators running.
    pub devices: AgentLimit,
    /// "Wait when memory is short".
    pub memory_guard: bool,
    /// Minutes before an idle simulator an agent started is turned off,
    /// `0` never.
    pub idle_off_min: u32,
    /// The level's own minutes.
    pub idle_off_default: u32,
    /// The projects' own simulators that grew are cleaned without asking.
    #[serde(default)]
    pub auto_clean: bool,
    /// Agents reuse the project's simulators and never delete one.
    #[serde(default)]
    pub steer_sims: bool,
    /// "On battery: at most N agents at once"; none while off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battery_agents: Option<u32>,
    /// With it on, new builds wait while on battery.
    #[serde(default)]
    pub battery_builds_wait: bool,
}

/// What `computer.set` changes; what is left out stays.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SetLimits {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<Computer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agents: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub builds: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub devices: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_guard: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idle_off_min: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_clean: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steer_sims: Option<bool>,
    /// Agents at once on battery, `0` turns the limit off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub battery_agents: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub battery_builds_wait: Option<bool>,
}

/// The top bar's word: nothing while calm.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadState {
    #[default]
    Calm,
    /// Memory has been short for a minute.
    MemoryShort,
    /// The CPU has been busy for two minutes.
    Busy,
}

/// The computer's load as the top bar shows it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Load {
    pub state: LoadState,
    /// Since when it has been so (milliseconds since the epoch), `0`
    /// while calm.
    pub since_ms: u64,
    /// Agents that wait for a place to start.
    pub waiting_agents: u32,
    /// Agents' builds and boots that wait, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waits: Vec<Wait>,
    /// Something has waited for over a minute.
    pub waiting_long: bool,
    pub memory: MemoryUse,
}

/// An agent's build or boot that waits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wait {
    pub session: SessionId,
    pub what: WaitFor,
    /// Its place in line, from 1.
    pub place: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitFor {
    Build,
    Device,
    Memory,
}

/// Where the memory goes, for the popover.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryUse {
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub simulators_bytes: u64,
    pub agents_bytes: u64,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Event, Request, Response};

    #[test]
    fn wire_format_is_stable() {
        let limit = |limit, default| AgentLimit {
            limit,
            default,
            min: 1,
            max: 8,
        };
        let limits = Limits {
            level: Computer::Balanced,
            custom: true,
            agents: limit(5, 5),
            builds: limit(1, 2),
            devices: limit(2, 2),
            memory_guard: true,
            idle_off_min: 5,
            idle_off_default: 5,
            auto_clean: false,
            steer_sims: false,
            battery_agents: Some(2),
            battery_builds_wait: true,
        };
        let pooled = PoolDevice {
            device: DeviceId::parse("A1B2C3D4-0000-4000-8000-000000000001")
                .unwrap_or_else(|_| unreachable!("a UUID")),
            name: "iPhone 17".into(),
            project: ProjectId("p1".into()),
            bytes: Some(11 << 30),
            used_ms: 1_000,
            grown: true,
            cleaned_ms: None,
        };
        let load = Load {
            state: LoadState::MemoryShort,
            since_ms: 1_000,
            waits: vec![Wait {
                session: SessionId("s2".into()),
                what: WaitFor::Device,
                place: 1,
            }],
            waiting_long: true,
            memory: MemoryUse {
                total_bytes: 24 << 30,
                simulators_bytes: 7 << 30,
                ..MemoryUse::default()
            },
            ..Load::default()
        };
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::Computer(ComputerRequest::Get),
                Request::Computer(ComputerRequest::Set(SetLimits {
                    devices: Some(1),
                    battery_agents: Some(0),
                    ..SetLimits::default()
                })),
                Request::Computer(ComputerRequest::Load),
                Request::Computer(ComputerRequest::IdleDevicesOff),
                Request::Computer(ComputerRequest::Devices),
                Request::Computer(ComputerRequest::CleanDevice {
                    device: pooled.device.clone(),
                }),
            ],
            "responses": [
                Response::Computer(ComputerResponse::Limits(limits.clone())),
                Response::Computer(ComputerResponse::Stopped { stopped: 2 }),
                Response::Computer(ComputerResponse::Devices(vec![pooled.clone()])),
            ],
            "events": [
                Event::from(ComputerEvent::Changed(limits)),
                Event::from(ComputerEvent::Load(load)),
                Event::from(ComputerEvent::Devices(vec![pooled])),
            ],
        }));
    }
}
