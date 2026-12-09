//! Each project's own simulators (`docs/specs/computer-limits.md`, "The
//! project's simulators"): agents reuse the ones they started or made and
//! shut them down when done, instead of making a fresh one for each check
//! and deleting it, which costs a boot each time and loses the person's
//! sign-ins. One that grew is offered for cleaning, or cleaned by itself
//! when the person turned that on.

use std::time::Duration;

use crate::Core;
use crate::agents::now_ms;
use crate::places::needs::SimChange;
use crate::protocol::agents::PooledSim;
use crate::protocol::computer::{ComputerEvent, PoolDevice};
use crate::protocol::projects::ProjectId;
use crate::protocol::simulator::{DeviceId, SimDevice};
use crate::protocol::{ErrorCode, ProtocolError};

/// Data past this is worth cleaning.
const GROWN_BYTES: u64 = 10 << 30;
/// Unused this long is worth cleaning.
const UNUSED_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// The clean button leaves one an agent used this recently.
const JUST_USED: Duration = Duration::from_secs(30);

fn pool(core: &Core) -> Vec<PooledSim> {
    core.project_store()
        .agent_settings()
        .map(|s| s.sim_pool)
        .unwrap_or_default()
}

/// The words that turn back `change` by `project`'s agent; `None` lets it
/// run.
pub(crate) async fn refuse_change(
    core: &Core,
    project: &ProjectId,
    change: SimChange,
) -> Option<String> {
    if !core
        .project_store()
        .agent_settings()
        .is_ok_and(|s| s.sim_steer)
    {
        return None;
    }
    match change {
        SimChange::Delete => Some(
            "Ovra: don't delete or erase simulators: the person's sign-ins and apps live \
             there, and the next check reuses it. Shut it down instead (`xcrun simctl shutdown \
             <id>`); Ovra cleans the project's simulators when they grow."
                .to_owned(),
        ),
        SimChange::Create => {
            let free = free(core, project).await;
            let first = free.first()?;
            Some(format!(
                "Ovra: this project has its own simulator to reuse: {} ({}, {}). Boot it \
                 (`xcrun simctl boot {}` or simulator_boot) instead of making a new one, and \
                 shut it down when done.",
                first.name,
                first.runtime,
                first.id.as_str(),
                first.id.as_str()
            ))
        }
    }
}

/// `project`'s own simulators that exist and that no other project's
/// agents run now.
async fn free(core: &Core, project: &ProjectId) -> Vec<SimDevice> {
    let Ok(found) = core.simulators().find().await else {
        return Vec::new();
    };
    let pool = pool(core);
    let state = core.simulator_state();
    let shared = state.shared().clone();
    found
        .devices
        .into_iter()
        .filter(|d| {
            pool.iter()
                .any(|p| p.device == d.id && &p.project == project)
                || shared.get(&d.id) == Some(project)
        })
        .filter(|d| !d.booted || shared.get(&d.id).is_none_or(|p| p == project))
        .collect()
}

/// `project`'s agents made `devices`: they are the project's to reuse.
pub(crate) fn made(core: &Core, project: &ProjectId, devices: &[DeviceId]) {
    add(core, project, devices, true);
}

/// `project`'s agents started `device`: the project's to reuse, though
/// it may be the person's own.
pub(crate) fn started(core: &Core, project: &ProjectId, device: &DeviceId) {
    add(core, project, std::slice::from_ref(device), false);
}

fn add(core: &Core, project: &ProjectId, devices: &[DeviceId], made: bool) {
    if devices.is_empty() {
        return;
    }
    let now = now_ms();
    let _ = crate::agents::change_settings(core.project_store(), |s| {
        for device in devices {
            let was_made = s.sim_pool.iter().any(|p| &p.device == device && p.made);
            s.sim_pool.retain(|p| &p.device != device);
            s.sim_pool.push(PooledSim {
                device: device.clone(),
                project: project.clone(),
                used_ms: now,
                made: made || was_made,
            });
        }
        Ok(())
    });
}

/// An agent stopped using `device`: its last use is now, if it is a
/// project's own.
pub(crate) fn used(core: &Core, device: &DeviceId) {
    if !pool(core).iter().any(|p| &p.device == device) {
        return;
    }
    let now = now_ms();
    let _ = crate::agents::change_settings(core.project_store(), |s| {
        for p in s.sim_pool.iter_mut().filter(|p| &p.device == device) {
            p.used_ms = now;
        }
        Ok(())
    });
}

/// Measures the projects' own simulators, forgets the ones gone, cleans
/// the grown ones that do not run when the person turned that on, and
/// tells the window.
pub(crate) async fn check(core: &Core) -> Vec<PoolDevice> {
    let pool = pool(core);
    let Ok(found) = core.simulators().find().await else {
        return Vec::new();
    };
    let gone: Vec<DeviceId> = pool
        .iter()
        .filter(|p| !found.devices.iter().any(|d| d.id == p.device))
        .map(|p| p.device.clone())
        .collect();
    if !gone.is_empty() {
        let _ = crate::agents::change_settings(core.project_store(), |s| {
            s.sim_pool.retain(|p| !gone.contains(&p.device));
            Ok(())
        });
    }
    let auto = core
        .project_store()
        .agent_settings()
        .is_ok_and(|s| s.sim_auto_clean);
    let now = now_ms();
    let mut devices = Vec::new();
    for p in pool {
        let Some(sim) = found.devices.iter().find(|d| d.id == p.device) else {
            continue;
        };
        let mut bytes = core.simulators().data_bytes(&p.device).await.ok().flatten();
        let unused = Duration::from_millis(now.saturating_sub(p.used_ms)) >= UNUSED_FOR;
        let mut grown = bytes.is_some_and(|b| b >= GROWN_BYTES) || unused;
        let mut cleaned_ms = None;
        // Only one an agent made is cleaned without asking.
        if grown
            && auto
            && p.made
            && !sim.booted
            && core.simulators().erase(&p.device).await.is_ok()
        {
            cleaned_ms = Some(now);
            grown = false;
            bytes = core.simulators().data_bytes(&p.device).await.ok().flatten();
        }
        devices.push(PoolDevice {
            device: p.device,
            name: sim.name.clone(),
            project: p.project,
            bytes,
            used_ms: p.used_ms,
            grown,
            cleaned_ms,
        });
    }
    if devices.iter().any(|d| d.cleaned_ms.is_some()) {
        let cleaned: Vec<DeviceId> = devices
            .iter()
            .filter(|d| d.cleaned_ms.is_some())
            .map(|d| d.device.clone())
            .collect();
        let _ = crate::agents::change_settings(core.project_store(), |s| {
            for p in s
                .sim_pool
                .iter_mut()
                .filter(|p| cleaned.contains(&p.device))
            {
                p.used_ms = now;
            }
            Ok(())
        });
    }
    core.emit(ComputerEvent::Devices(devices.clone()));
    devices
}

/// [`check`] in the background, after a project's simulator stopped.
pub(crate) fn check_later(core: &Core) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let core = core.clone();
    runtime.spawn(async move {
        check(&core).await;
    });
}

/// `computer.clean_device`: erases one of the projects' own simulators. One
/// an agent started and does not use now is shut down first; any other
/// that runs is left alone.
pub(crate) async fn clean(
    core: &Core,
    device: &DeviceId,
) -> Result<Vec<PoolDevice>, ProtocolError> {
    if !pool(core).iter().any(|p| &p.device == device) {
        return Err(ProtocolError::new(
            ErrorCode::NotFound,
            "that simulator is no project's own",
        ));
    }
    let found = core.simulators().find().await?;
    let booted = found.devices.iter().any(|d| &d.id == device && d.booted);
    if booted {
        let state = core.simulator_state();
        let agents = state.agents_booted().contains_key(device);
        let recent = state
            .last_used()
            .get(device)
            .is_some_and(|at| at.elapsed() < JUST_USED);
        if !agents || recent {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                "it is in use: clean it once it stops",
            ));
        }
        super::idle::shut_now(core, device).await?;
    }
    core.simulators().erase(device).await?;
    Ok(check(core).await)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::Core;
    use crate::fakes::{FakeSimulators, MemoryProjects};
    use crate::places::needs::SimChange;
    use crate::protocol::projects::ProjectId;
    use crate::protocol::simulator::DeviceId;

    const IPHONE: &str = "A1B2C3D4-0000-4000-8000-000000000001";

    #[tokio::test]
    async fn agents_reuse_the_projects_simulator_and_never_delete_one() {
        let core = Core::builder("test")
            .projects(Arc::new(MemoryProjects::default()))
            .simulators(Arc::new(FakeSimulators::mac()))
            .build();
        let p1 = ProjectId("p1".into());
        let p2 = ProjectId("p2".into());
        // Off by default: a project's own pool decides.
        assert_eq!(
            super::refuse_change(&core, &p1, SimChange::Delete).await,
            None
        );
        crate::agents::change_settings(core.project_store(), |s| {
            s.sim_steer = true;
            Ok(())
        })
        .unwrap_or_else(|e| panic!("{e:?}"));
        // Nothing of its own yet: it may make one.
        assert_eq!(
            super::refuse_change(&core, &p1, SimChange::Create).await,
            None
        );
        let iphone = DeviceId::parse(IPHONE).unwrap_or_else(|_| unreachable!("a UUID"));
        super::made(&core, &p1, &[iphone]);
        let words = super::refuse_change(&core, &p1, SimChange::Create)
            .await
            .unwrap_or_else(|| panic!("a second one was made"));
        assert!(
            words.contains("iPhone 16") && words.contains(IPHONE),
            "{words}"
        );
        // Another project's is not offered.
        assert_eq!(
            super::refuse_change(&core, &p2, SimChange::Create).await,
            None
        );
        let delete = super::refuse_change(&core, &p1, SimChange::Delete).await;
        assert!(delete.is_some_and(|w| w.contains("Shut it down")));
    }

    #[tokio::test]
    async fn a_grown_simulator_is_offered_for_cleaning_or_cleaned_when_asked_to() {
        let sims = Arc::new(FakeSimulators::mac());
        let core = Core::builder("test")
            .projects(Arc::new(MemoryProjects::default()))
            .simulators(sims.clone())
            .build();
        let p1 = ProjectId("p1".into());
        let iphone = DeviceId::parse(IPHONE).unwrap_or_else(|_| unreachable!("a UUID"));
        super::made(&core, &p1, std::slice::from_ref(&iphone));
        let size = |n: u64| {
            sims.sizes
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(iphone.clone(), n << 30);
        };
        size(3);
        let listed = super::check(&core).await;
        assert_eq!(listed.len(), 1);
        assert!(!listed[0].grown);
        size(12);
        let listed = super::check(&core).await;
        assert!(listed[0].grown);
        // Nothing is erased until the person says so.
        assert!(
            sims.erased
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty()
        );
        let cleaned = super::clean(&core, &iphone)
            .await
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(!cleaned[0].grown);
        assert_eq!(
            sims.erased.lock().unwrap_or_else(|e| e.into_inner()).len(),
            1
        );

        // With auto-clean on, a grown one that does not run is cleaned.
        let _ = crate::agents::change_settings(core.project_store(), |s| {
            s.sim_auto_clean = true;
            Ok(())
        });
        size(12);
        let listed = super::check(&core).await;
        assert!(listed[0].cleaned_ms.is_some() && !listed[0].grown);
        assert_eq!(
            sims.erased.lock().unwrap_or_else(|e| e.into_inner()).len(),
            2
        );
        // One agents only started may be the person's own: offered, never
        // cleaned by itself.
        let _ = crate::agents::change_settings(core.project_store(), |s| {
            s.sim_pool[0].made = false;
            Ok(())
        });
        size(12);
        let listed = super::check(&core).await;
        assert!(listed[0].grown && listed[0].cleaned_ms.is_none());
        assert_eq!(
            sims.erased.lock().unwrap_or_else(|e| e.into_inner()).len(),
            2
        );
        // A simulator the person deleted leaves the pool.
        sims.found
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .devices
            .clear();
        assert!(super::check(&core).await.is_empty());
        assert!(super::pool(&core).is_empty());
    }
}
