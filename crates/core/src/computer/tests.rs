use std::sync::Arc;

use crate::Core;
use crate::fakes::MemoryProjects;
use crate::protocol::computer::{ComputerRequest, ComputerResponse, Limits, SetLimits};
use crate::protocol::team::Computer;
use crate::protocol::{ErrorCode, Request, Response};

fn core() -> Core {
    Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .build()
}

async fn ask(core: &Core, request: ComputerRequest) -> Result<Limits, ErrorCode> {
    match core.handle(Request::Computer(request)).await {
        Ok(Response::Computer(ComputerResponse::Limits(limits))) => Ok(limits),
        Ok(other) => panic!("{other:?}"),
        Err(e) => Err(e.code),
    }
}

async fn set(core: &Core, set: SetLimits) -> Result<Limits, ErrorCode> {
    ask(core, ComputerRequest::Set(set)).await
}

#[tokio::test]
async fn each_level_has_its_own_numbers() {
    let core = core();
    let limits = ask(&core, ComputerRequest::Get)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(limits.level, Computer::Balanced);
    assert!(!limits.custom);
    assert_eq!(
        (
            limits.agents.limit,
            limits.builds.limit,
            limits.devices.limit,
            limits.idle_off_min
        ),
        (3, 2, 2, 5)
    );
    assert!(limits.memory_guard);
    for (level, numbers) in [
        (Computer::Light, (2, 1, 1, 2)),
        (Computer::Most, (6, 3, 3, 15)),
    ] {
        let limits = set(
            &core,
            SetLimits {
                level: Some(level),
                ..SetLimits::default()
            },
        )
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(
            (
                limits.agents.limit,
                limits.builds.limit,
                limits.devices.limit,
                limits.idle_off_min
            ),
            numbers
        );
    }
}

#[tokio::test]
async fn own_numbers_show_as_custom_until_a_level_is_picked() {
    let core = core();
    let limits = set(
        &core,
        SetLimits {
            builds: Some(4),
            idle_off_min: Some(0),
            memory_guard: Some(false),
            ..SetLimits::default()
        },
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    assert!(limits.custom);
    assert_eq!((limits.builds.limit, limits.idle_off_min), (4, 0));
    assert!(!limits.memory_guard);
    // The level's own number is no number of the person's.
    let limits = set(
        &core,
        SetLimits {
            builds: Some(2),
            idle_off_min: Some(5),
            ..SetLimits::default()
        },
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    assert!(!limits.custom);
    let limits = set(
        &core,
        SetLimits {
            devices: Some(3),
            ..SetLimits::default()
        },
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    assert!(limits.custom);
    let limits = set(
        &core,
        SetLimits {
            level: Some(Computer::Light),
            ..SetLimits::default()
        },
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    assert!(!limits.custom);
    assert_eq!(limits.devices.limit, 1);
    // The guard is a switch of its own: a level leaves it.
    assert!(!limits.memory_guard);
}

#[tokio::test]
async fn numbers_out_of_range_are_refused() {
    let core = core();
    for bad in [
        SetLimits {
            builds: Some(0),
            ..SetLimits::default()
        },
        SetLimits {
            devices: Some(9),
            ..SetLimits::default()
        },
        SetLimits {
            idle_off_min: Some(241),
            ..SetLimits::default()
        },
    ] {
        assert_eq!(set(&core, bad).await, Err(ErrorCode::BadRequest));
    }
}

#[tokio::test]
async fn a_level_or_agents_number_picked_elsewhere_reaches_the_computer_pane() {
    use crate::protocol::Event;
    use crate::protocol::agents::AgentsRequest;
    use crate::protocol::computer::ComputerEvent;
    use crate::protocol::team::TeamRequest;
    let core = core();
    set(
        &core,
        SetLimits {
            builds: Some(4),
            ..SetLimits::default()
        },
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    let mut rx = core.subscribe();
    // The Coordinator's setup page picks a level: the person's own numbers go, as in Settings.
    core.handle(Request::Team(TeamRequest::SetComputer {
        computer: Computer::Light,
    }))
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    let limits = ask(&core, ComputerRequest::Get)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        (limits.level, limits.custom, limits.builds.limit),
        (Computer::Light, false, 1)
    );
    // Settings > Agents or an agent's request sets the agents' number.
    core.handle(Request::Agents(AgentsRequest::SetLimit { limit: 5 }))
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    let mut seen = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if let Event::Computer(ComputerEvent::Changed(limits)) = event {
            seen.push((limits.level, limits.agents.limit));
        }
    }
    assert_eq!(seen, [(Computer::Light, 2), (Computer::Light, 5)]);
}
