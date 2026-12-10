//! How much of the computer agents may use, for the whole app
//! (`docs/specs/computer-limits.md`): the level and the person's own
//! numbers, and the top bar's load word ([`load`]).

pub(crate) mod battery;
pub(crate) mod load;

use crate::Core;
use crate::protocol::agents::{AgentLimit, AgentSettings};
use crate::protocol::computer::{
    ComputerEvent, ComputerRequest, ComputerResponse, Limits, SetLimits,
};
use crate::protocol::team::Computer;
use crate::protocol::{ErrorCode, ProtocolError, Response};

type Result<T> = std::result::Result<T, ProtocolError>;

/// The fewest and most of one kind of place a person may choose.
const MIN: u32 = 1;
const MAX: u32 = 8;
/// The longest idle time a person may choose, in minutes.
const MAX_IDLE_MIN: u32 = 240;

pub(crate) async fn handle(core: &Core, request: ComputerRequest) -> Result<Response> {
    let response = match request {
        ComputerRequest::Get => ComputerResponse::Limits(limits(core)),
        ComputerRequest::Set(set) => ComputerResponse::Limits(self::set(core, set)?),
        ComputerRequest::Load => ComputerResponse::Load(crate::resources::load(core)),
        ComputerRequest::IdleDevicesOff => ComputerResponse::Stopped {
            stopped: crate::simulator::idle_off(core).await,
        },
        ComputerRequest::Devices => {
            ComputerResponse::Devices(crate::simulator::pool_check(core).await)
        }
        ComputerRequest::CleanDevice { device } => {
            ComputerResponse::Devices(crate::simulator::pool_clean(core, &device).await?)
        }
    };
    Ok(Response::Computer(response))
}

/// Builds that may run at once at each level.
pub(crate) fn default_builds(computer: Computer) -> u32 {
    match computer {
        Computer::Light => 1,
        Computer::Balanced => 2,
        Computer::Most => 3,
    }
}

/// Simulators and emulators that may run at once at each level.
pub(crate) fn default_devices(computer: Computer) -> u32 {
    match computer {
        Computer::Light => 1,
        Computer::Balanced => 2,
        Computer::Most => 3,
    }
}

/// Minutes before an idle simulator an agent started is turned off.
pub(crate) fn default_idle_min(computer: Computer) -> u32 {
    match computer {
        Computer::Light => 2,
        Computer::Balanced => 5,
        Computer::Most => 15,
    }
}

fn settings(core: &Core) -> AgentSettings {
    core.project_store().agent_settings().unwrap_or_default()
}

fn ranged(n: Option<u32>) -> Option<u32> {
    n.filter(|n| (MIN..=MAX).contains(n))
}

/// Builds that may run at once now.
pub(crate) fn builds(core: &Core) -> u32 {
    let s = settings(core);
    ranged(s.builds_at_once).unwrap_or_else(|| default_builds(s.computer))
}

/// Simulators that may run at once now.
pub(crate) fn devices(core: &Core) -> u32 {
    let s = settings(core);
    ranged(s.devices_at_once).unwrap_or_else(|| default_devices(s.computer))
}

/// Minutes before an idle simulator an agent started is turned off, `0`
/// never.
pub(crate) fn idle_min(core: &Core) -> u32 {
    let s = settings(core);
    s.idle_device_off_min
        .filter(|n| *n <= MAX_IDLE_MIN)
        .unwrap_or_else(|| default_idle_min(s.computer))
}

/// The limits as Settings > Computer shows them.
pub(crate) fn limits(core: &Core) -> Limits {
    let s = settings(core);
    let agents = crate::orchestration::limit(core);
    let of = |limit, default| AgentLimit {
        limit,
        default,
        min: MIN,
        max: MAX,
    };
    Limits {
        level: s.computer,
        custom: agents.limit != agents.default
            || s.builds_at_once.is_some()
            || s.devices_at_once.is_some()
            || s.idle_device_off_min.is_some(),
        agents,
        builds: of(builds(core), default_builds(s.computer)),
        devices: of(devices(core), default_devices(s.computer)),
        memory_guard: !s.memory_guard_off,
        idle_off_min: idle_min(core),
        idle_off_default: default_idle_min(s.computer),
        auto_clean: s.sim_auto_clean,
        steer_sims: s.sim_steer,
        battery_agents: s.battery_agents,
        battery_builds_wait: !s.battery_builds_run,
    }
}

/// `computer.set`: a level drops the person's own numbers; a number equal
/// to the level's is no number of their own.
fn set(core: &Core, set: SetLimits) -> Result<Limits> {
    let out_of_range = |what: &str, n: Option<u32>, max: u32, min: u32| {
        n.filter(|n| !(min..=max).contains(n)).map(|_| {
            ProtocolError::new(
                ErrorCode::BadRequest,
                format!("{what} must be between {min} and {max}"),
            )
        })
    };
    if let Some(e) = out_of_range("builds", set.builds, MAX, MIN)
        .or_else(|| out_of_range("simulators", set.devices, MAX, MIN))
        .or_else(|| out_of_range("the idle minutes", set.idle_off_min, MAX_IDLE_MIN, 0))
        .or_else(|| out_of_range("agents on battery", set.battery_agents, MAX, 0))
    {
        return Err(e);
    }
    if let Some(level) = set.level {
        crate::orchestration::set_computer(core, level)?;
    }
    if let Some(agents) = set.agents {
        crate::orchestration::set_limit(core, agents)?;
    }
    crate::agents::change_settings(core.project_store(), |s| {
        if let Some(n) = set.builds {
            s.builds_at_once = (n != default_builds(s.computer)).then_some(n);
        }
        if let Some(n) = set.devices {
            s.devices_at_once = (n != default_devices(s.computer)).then_some(n);
        }
        if let Some(n) = set.idle_off_min {
            s.idle_device_off_min = (n != default_idle_min(s.computer)).then_some(n);
        }
        if let Some(on) = set.memory_guard {
            s.memory_guard_off = !on;
        }
        if let Some(on) = set.auto_clean {
            s.sim_auto_clean = on;
        }
        if let Some(on) = set.steer_sims {
            s.sim_steer = on;
        }
        if let Some(n) = set.battery_agents {
            s.battery_agents = (n > 0).then_some(n);
        }
        if let Some(on) = set.battery_builds_wait {
            s.battery_builds_run = !on;
        }
        Ok(())
    })?;
    if set.battery_agents.is_some() || set.battery_builds_wait.is_some() {
        battery::setting_changed(core);
    }
    let limits = limits(core);
    core.emit(ComputerEvent::Changed(limits.clone()));
    // A higher cap lets waiting work go on.
    crate::places::freed(core);
    Ok(limits)
}

#[cfg(test)]
mod tests;
