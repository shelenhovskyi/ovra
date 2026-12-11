use crate::fakes::wait;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use crate::Core;
use crate::fakes::{FakePowerSource, MemoryProjects};
use crate::protocol::Request;
use crate::protocol::agents::SessionId;
use crate::protocol::computer::{ComputerRequest, ComputerResponse, Limits, SetLimits};
use crate::protocol::projects::ProjectId;
use crate::protocol::{Response, team::Computer};

fn core() -> (Core, Arc<FakePowerSource>) {
    let power = Arc::new(FakePowerSource::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .power_source(power.clone())
        .build();
    (core, power)
}

async fn set(core: &Core, set: SetLimits) -> Limits {
    match core
        .handle(Request::Computer(ComputerRequest::Set(set)))
        .await
    {
        Ok(Response::Computer(ComputerResponse::Limits(limits))) => limits,
        other => panic!("{other:?}"),
    }
}

fn p() -> ProjectId {
    ProjectId("p1".into())
}

fn cap(core: &Core) -> u32 {
    crate::orchestration::capacity(core, &p()).limit
}

/// Waits for the cap to become `n`: what a reading changes is kept a moment
/// after the read itself, so a fixed wait after the read is a race.
async fn cap_becomes(core: &Core, n: u32) {
    for _ in 0..2000 {
        if cap(core) == n {
            return;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert_eq!(cap(core), n);
}

/// Waits for the reading loop to have read `n` times in all.
async fn read_times(power: &FakePowerSource, n: usize) {
    for _ in 0..2000 {
        if power.reads.load(Ordering::SeqCst) >= n {
            // And for what it read to be kept.
            tokio::time::sleep(Duration::from_millis(1)).await;
            return;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    panic!("the power source was not read");
}

/// Moves the clock a poll ahead until the cap becomes `n`: on a busy
/// machine the loop may still be in a read that started before the power
/// changed, and then only a later reading sees the change.
async fn polls_until_cap(core: &Core, n: u32) {
    for _ in 0..2000 {
        if cap(core) == n {
            return;
        }
        tokio::time::pause();
        tokio::time::advance(super::POLL).await;
        tokio::time::resume();
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert_eq!(cap(core), n);
}

#[tokio::test]
async fn off_by_default_the_battery_is_never_read() {
    let (core, power) = core();
    power.set(true);
    let limits = set(
        &core,
        SetLimits {
            level: Some(Computer::Balanced),
            ..SetLimits::default()
        },
    )
    .await;
    assert_eq!(limits.battery_agents, None);
    wait::settle().await;
    assert_eq!(power.reads.load(Ordering::SeqCst), 0);
    cap_becomes(&core, 3).await;
    assert!(!super::builds_wait(&core));
}

#[tokio::test]
async fn on_battery_fewer_agents_start_and_builds_wait_until_power_returns() {
    let (core, power) = core();
    power.set(true);
    let limits = set(
        &core,
        SetLimits {
            battery_agents: Some(2),
            ..SetLimits::default()
        },
    )
    .await;
    assert_eq!(
        (limits.battery_agents, limits.battery_builds_wait),
        (Some(2), true)
    );
    read_times(&power, 1).await;
    cap_becomes(&core, 2).await;
    // Settings still shows the person's own number.
    assert_eq!(crate::computer::limits(&core).agents.limit, 3);
    let words = crate::places::take(
        &core,
        &SessionId("s1".into()),
        &p(),
        Some("a"),
        "cargo build",
    )
    .await
    .err()
    .unwrap_or_else(|| panic!("a build ran on battery"));
    assert!(words.contains("runs on battery"), "{words}");

    // Builds may run on battery when the person says so.
    set(
        &core,
        SetLimits {
            battery_builds_wait: Some(false),
            ..SetLimits::default()
        },
    )
    .await;
    read_times(&power, 2).await;
    assert!(!super::builds_wait(&core));
    cap_becomes(&core, 2).await;

    // Back on mains power at the next reading, a minute later.
    power.set(false);
    polls_until_cap(&core, 3).await;
    assert!(power.reads.load(Ordering::SeqCst) >= 3);
}

#[tokio::test]
async fn turning_it_off_returns_the_cap_at_once() {
    let (core, power) = core();
    power.set(true);
    set(
        &core,
        SetLimits {
            battery_agents: Some(1),
            ..SetLimits::default()
        },
    )
    .await;
    read_times(&power, 1).await;
    cap_becomes(&core, 1).await;
    let limits = set(
        &core,
        SetLimits {
            battery_agents: Some(0),
            ..SetLimits::default()
        },
    )
    .await;
    assert_eq!(limits.battery_agents, None);
    cap_becomes(&core, 3).await;
}
