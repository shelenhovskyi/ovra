use std::sync::Arc;

use crate::Core;
use crate::fakes::{FakeSimulators, MemoryProjects};
use crate::protocol::Request;
use crate::protocol::agents::SessionId;
use crate::protocol::computer::{ComputerRequest, SetLimits, WaitFor};
use crate::protocol::projects::ProjectId;
use crate::protocol::simulator::DeviceId;

const IPHONE: &str = "A1B2C3D4-0000-4000-8000-000000000001";

async fn core(builds: u32, devices: u32) -> (Core, Arc<FakeSimulators>) {
    let sims = Arc::new(FakeSimulators::mac());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .simulators(sims.clone())
        .build();
    core.handle(Request::Computer(ComputerRequest::Set(SetLimits {
        builds: Some(builds),
        devices: Some(devices),
        ..SetLimits::default()
    })))
    .await
    .unwrap_or_else(|e| panic!("{e}"));
    (core, sims)
}

fn s(n: &str) -> SessionId {
    SessionId(n.into())
}

fn p() -> ProjectId {
    ProjectId("p1".into())
}

fn set_booted(sims: &FakeSimulators, booted: bool) {
    let mut found = sims.found.lock().unwrap_or_else(|e| e.into_inner());
    found.devices[0].booted = booted;
}

/// Lets spawned work (a waiter told, a boot noticed) run.
async fn settle() {
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
}

#[tokio::test]
async fn commands_that_build_nothing_never_wait() {
    let (core, _) = core(1, 1).await;
    for command in ["ls -la", "git status", "xcodebuild -list", "cargo fmt"] {
        assert_eq!(
            super::take(&core, &s("s1"), &p(), Some("c1"), command).await,
            Ok(())
        );
    }
    assert!(super::waits(&core).0.is_empty());
}

#[tokio::test]
async fn a_build_past_the_limit_waits_in_line_and_gets_the_kept_place() {
    let (core, _) = core(1, 1).await;
    assert_eq!(
        super::take(&core, &s("s1"), &p(), Some("a"), "cargo build").await,
        Ok(())
    );
    let words = super::take(
        &core,
        &s("s2"),
        &p(),
        Some("b"),
        "xcodebuild -scheme App build",
    )
    .await
    .err()
    .unwrap_or_else(|| panic!("the second build ran"));
    assert!(words.contains("a build place (1st in line)"), "{words}");
    assert!(words.contains("1 builds already run"), "{words}");
    let third = super::take(&core, &s("s3"), &p(), Some("c"), "swift build").await;
    assert!(third.is_err_and(|w| w.contains("2nd in line")));
    let (waits, oldest) = super::waits(&core);
    assert_eq!(
        waits
            .iter()
            .map(|w| (w.session.0.as_str(), w.what, w.place))
            .collect::<Vec<_>>(),
        [("s2", WaitFor::Build, 1), ("s3", WaitFor::Build, 2)]
    );
    assert!(oldest.is_some());

    super::call_ended(&core, &s("s1"), Some("a"));
    settle().await;
    // The place is kept for the first in line: the third still waits,
    // even though no build runs.
    assert!(
        super::take(&core, &s("s3"), &p(), Some("c"), "swift build")
            .await
            .is_err()
    );
    assert_eq!(
        super::take(&core, &s("s2"), &p(), Some("b2"), "cargo test").await,
        Ok(())
    );
    assert_eq!(super::waits(&core).0.len(), 1);
    // A turn that ends frees what its calls held.
    super::turn_ended(&core, &s("s2"));
    settle().await;
    assert_eq!(
        super::take(&core, &s("s3"), &p(), Some("c"), "swift build").await,
        Ok(())
    );
    assert!(super::waits(&core).0.is_empty());
}

#[tokio::test]
async fn a_running_simulator_takes_a_place_and_an_ended_session_waits_no_more() {
    let (core, sims) = core(1, 1).await;
    set_booted(&sims, true);
    let words = super::take(&core, &s("s1"), &p(), Some("a"), "xcrun simctl boot X")
        .await
        .err()
        .unwrap_or_else(|| panic!("a second simulator started"));
    assert!(words.contains("a simulator place"), "{words}");
    super::session_ended(&core, &s("s1"));
    assert!(super::waits(&core).0.is_empty());
}

#[tokio::test]
async fn a_simulator_an_agent_starts_from_the_shell_is_the_agents() {
    let (core, sims) = core(2, 1).await;
    assert_eq!(
        super::take(&core, &s("s1"), &p(), Some("a"), "xcrun simctl boot A1B2").await,
        Ok(())
    );
    set_booted(&sims, true);
    super::call_ended(&core, &s("s1"), Some("a"));
    settle().await;
    let iphone = DeviceId::parse(IPHONE).unwrap_or_else(|_| unreachable!("a UUID"));
    assert_eq!(crate::simulator::agents_devices(&core, &p()), [iphone]);
    // Its own project's next boot shares it rather than waiting.
    assert_eq!(
        super::take(&core, &s("s2"), &p(), Some("b"), "xcrun simctl boot A1B2").await,
        Ok(())
    );
    // Another project's waits.
    let other = ProjectId("p2".into());
    assert!(
        super::take(&core, &s("s3"), &other, Some("c"), "xcrun simctl boot A1B2")
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_simulator_an_agent_makes_is_reused_next_time() {
    let (core, sims) = core(1, 1).await;
    crate::agents::change_settings(core.project_store(), |s| {
        s.sim_steer = true;
        Ok(())
    })
    .unwrap_or_else(|e| panic!("{e:?}"));
    // The fake's one iPhone is nobody's: the first check may make its own.
    let make = "xcrun simctl create bug63964 'iPhone 17'";
    assert_eq!(
        super::take(&core, &s("s1"), &p(), Some("a"), make).await,
        Ok(())
    );
    {
        let mut found = sims.found.lock().unwrap_or_else(|e| e.into_inner());
        let mut made = found.devices[0].clone();
        made.id = DeviceId::parse("A1B2C3D4-0000-4000-8000-000000000002")
            .unwrap_or_else(|_| unreachable!("a UUID"));
        made.name = "bug63964".into();
        found.devices.push(made);
    }
    super::call_ended(&core, &s("s1"), Some("a"));
    settle().await;
    let again = super::take(&core, &s("s2"), &p(), Some("b"), make).await;
    assert!(again.is_err_and(|w| w.contains("bug63964")));
    let delete = "xcrun simctl delete A1B2C3D4-0000-4000-8000-000000000002";
    assert!(
        super::take(&core, &s("s2"), &p(), Some("c"), delete)
            .await
            .is_err()
    );
    // Turned back, not waiting in line.
    assert!(super::waits(&core).0.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_kept_place_stays_kept_as_long_as_it_was_when_another_is_refused() {
    let (core, sims) = core(1, 1).await;
    // A simulator runs: the one device place is taken.
    set_booted(&sims, true);
    assert_eq!(
        super::take(&core, &s("s1"), &p(), Some("a"), "cargo build").await,
        Ok(())
    );
    assert!(
        super::take(&core, &s("s2"), &p(), Some("b"), "cargo build")
            .await
            .is_err()
    );
    super::call_ended(&core, &s("s1"), Some("a"));
    settle().await;
    // s2's build place is kept; its test also needs a simulator, which waits.
    tokio::time::advance(std::time::Duration::from_secs(100)).await;
    let other = ProjectId("p2".into());
    let test = "xcodebuild -scheme A -destination 'platform=iOS Simulator,name=X' test";
    let words = super::take(&core, &s("s2"), &other, Some("c"), test).await;
    assert!(words.is_err_and(|w| w.contains("a simulator place")));
    {
        let inner = core.places().lock();
        assert!(inner.held.is_empty(), "{:?}", inner.held);
        assert_eq!(inner.kept.len(), 1);
        assert_eq!(inner.kept[0].kind, super::Kind::Build);
    }
    // Still kept for s2 now, and gone when its first three minutes end.
    assert!(
        super::take(&core, &s("s3"), &p(), Some("d"), "cargo build")
            .await
            .is_err()
    );
    tokio::time::advance(std::time::Duration::from_secs(81)).await;
    super::session_ended(&core, &s("s3"));
    assert_eq!(
        super::take(&core, &s("s3"), &p(), Some("d"), "cargo build").await,
        Ok(())
    );
}
