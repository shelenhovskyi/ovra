//! Simulators agents started are turned off when nobody uses them
//! (`docs/specs/computer-limits.md`, "Simulators"): after the Computer
//! level's idle minutes with no agent call to them and no frame shown in
//! the tab. One the person started stays on.

use std::time::Duration;

use tokio::time::Instant;

use crate::Core;
use crate::protocol::ProtocolError;
use crate::protocol::projects::ProjectId;
use crate::protocol::simulator::DeviceId;

/// How often a watched simulator is looked at.
const LOOK_EVERY: Duration = Duration::from_secs(30);
/// The idle-off button leaves one used this recently.
const JUST_USED: Duration = Duration::from_secs(30);

/// `device` was used now: by an agent's call or a frame the tab showed.
pub(crate) fn touch(core: &Core, device: &DeviceId) {
    core.simulator_state()
        .last_used()
        .insert(device.clone(), Instant::now());
}

/// The simulators `project`'s agents started.
pub(crate) fn agents_devices(core: &Core, project: &ProjectId) -> Vec<DeviceId> {
    core.simulator_state()
        .agents_booted()
        .iter()
        .filter(|(_, p)| *p == project)
        .map(|(d, _)| d.clone())
        .collect()
}

/// `project`'s agent started `device`: it is theirs to share, and it is
/// turned off once idle.
pub(crate) fn agent_booted(core: &Core, device: &DeviceId, project: &ProjectId) {
    let state = core.simulator_state();
    state.share_if_nobodys(device, project);
    state
        .agents_booted()
        .insert(device.clone(), project.clone());
    super::pool::started(core, project, device);
    touch(core, device);
    watch(core, device);
}

/// An agent's shell command started `device` (`xcrun simctl boot`): it is
/// the agents' as if `simulator_boot` started it.
pub(crate) fn shell_booted(
    core: &Core,
    device: &DeviceId,
    project: &ProjectId,
    session: &crate::protocol::agents::SessionId,
) {
    if core.simulator_state().agents_booted().contains_key(device) {
        return;
    }
    core.follow_device(device, project, Some(session));
    agent_booted(core, device, project);
}

fn idle_for(core: &Core) -> Option<Duration> {
    match crate::computer::idle_min(core) {
        0 => None,
        n => Some(Duration::from_secs(u64::from(n) * 60)),
    }
}

/// Looks at `device` every [`LOOK_EVERY`] until it stops, is no longer
/// the agents', or has been idle too long and is turned off.
fn watch(core: &Core, device: &DeviceId) {
    if !core.simulator_state().watched().insert(device.clone()) {
        return;
    }
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let weak = core.downgrade();
    let device = device.clone();
    runtime.spawn(async move {
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            let Some(core) = weak.upgrade() else {
                return;
            };
            if !core.simulator_state().agents_booted().contains_key(&device) {
                break;
            }
            let Some(idle) = idle_for(&core) else {
                continue;
            };
            // A build or test of its project may be using it.
            if let Some(project) = core.simulator_state().agents_booted().get(&device).cloned()
                && crate::places::busy(&core, &project)
            {
                touch(&core, &device);
                continue;
            }
            let used = core.simulator_state().last_used().get(&device).copied();
            if used.is_none_or(|at| at.elapsed() >= idle) {
                shut(&core, &device).await;
                break;
            }
        }
        if let Some(core) = weak.upgrade() {
            core.simulator_state().watched().remove(&device);
        }
    });
}

/// Turns `device` off and forgets it was anyone's.
async fn shut(core: &Core, device: &DeviceId) -> bool {
    shut_now(core, device).await.is_ok()
}

/// [`shut`], with why it failed.
pub(super) async fn shut_now(core: &Core, device: &DeviceId) -> Result<(), ProtocolError> {
    let state = core.simulator_state();
    let acting = state.acting(device);
    let _acting = acting.lock().await;
    core.simulators().shutdown(device).await?;
    core.unfollow_device(device);
    state.share(device, None);
    state.agents_booted().remove(device);
    stopped(core, device);
    Ok(())
}

/// An agents' simulator stopped: places free, its last use is noted and
/// the projects' own simulators are measured.
pub(crate) fn stopped(core: &Core, device: &DeviceId) {
    crate::places::devices_changed(core);
    super::pool::used(core, device);
    super::pool::check_later(core);
}

/// `computer.idle_devices_off`: every simulator agents started that no
/// agent used in the last moments is turned off; how many.
pub(crate) async fn idle_off(core: &Core) -> u32 {
    let devices: Vec<DeviceId> = core
        .simulator_state()
        .agents_booted()
        .keys()
        .cloned()
        .collect();
    let mut stopped = 0;
    for device in devices {
        let used = core.simulator_state().last_used().get(&device).copied();
        if used.is_some_and(|at| at.elapsed() < JUST_USED) {
            continue;
        }
        if shut(core, &device).await {
            stopped += 1;
        }
    }
    stopped
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use crate::Core;
    use crate::fakes::{FakeSimulators, MemoryProjects};
    use crate::protocol::Request;
    use crate::protocol::agents::SessionId;
    use crate::protocol::computer::{ComputerRequest, SetLimits};
    use crate::protocol::projects::ProjectId;
    use crate::protocol::simulator::DeviceId;

    fn running(sims: &FakeSimulators) -> bool {
        sims.found.lock().unwrap_or_else(|e| e.into_inner()).devices[0].booted
    }

    #[tokio::test(start_paused = true)]
    async fn an_idle_simulator_agents_started_turns_off_but_not_while_its_project_builds() {
        let sims = Arc::new(FakeSimulators::mac());
        let core = Core::builder("test")
            .projects(Arc::new(MemoryProjects::default()))
            .simulators(sims.clone())
            .build();
        core.handle(Request::Computer(ComputerRequest::Set(SetLimits {
            idle_off_min: Some(2),
            ..SetLimits::default()
        })))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
        let iphone = DeviceId::parse("A1B2C3D4-0000-4000-8000-000000000001")
            .unwrap_or_else(|_| unreachable!("a UUID"));
        let project = ProjectId("p1".into());
        sims.found.lock().unwrap_or_else(|e| e.into_inner()).devices[0].booted = true;
        super::agent_booted(&core, &iphone, &project);

        // Used just now: the button leaves it.
        assert_eq!(super::idle_off(&core).await, 0);
        // A build of its project holds a place: a test may run on it.
        let session = SessionId("s1".into());
        let build = "xcodebuild -scheme A build";
        assert_eq!(
            crate::places::take(&core, &session, &project, Some("a"), build).await,
            Ok(())
        );
        tokio::time::sleep(Duration::from_secs(5 * 60)).await;
        assert!(running(&sims));
        crate::places::call_ended(&core, &session, Some("a"));
        tokio::time::sleep(Duration::from_secs(60)).await;
        assert!(running(&sims));
        tokio::time::sleep(Duration::from_secs(2 * 60)).await;
        assert!(!running(&sims));
    }
}
