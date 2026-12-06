//! Instruments recordings for agents.

use super::{agent, code, fixture, iphone};
use crate::fakes::FakeSimulators;
use crate::protocol::ErrorCode;
use crate::protocol::simulator::{SimProfileKind, SimProfileQuery};

fn time(seconds: u32) -> SimProfileQuery {
    SimProfileQuery {
        kind: SimProfileKind::Time,
        seconds,
        bundle: "com.example.demo".into(),
    }
}

#[tokio::test]
async fn a_worker_records_its_running_app_one_recording_at_a_time() {
    let (core, _, sims) = fixture(&["App.xcodeproj/x"], FakeSimulators::mac()).await;
    let me = agent(&core, false).await;
    core.simulator_boot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let early = core.simulator_profile(&me, &iphone(), &time(5)).await;
    assert_eq!(code(early), Err(ErrorCode::NotFound), "not running yet");
    sims.apps
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((iphone(), "launch com.example.demo".into()));
    let found = core
        .simulator_profile(&me, &iphone(), &time(5))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(found.hot[0].name, "-[LoginView layout]");
    assert_eq!(
        code(core.simulator_profile(&me, &iphone(), &time(61)).await),
        Err(ErrorCode::BadRequest)
    );
    // Another recording of the device waits for none: it is refused.
    core.simulator_state()
        .profiling
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(iphone());
    assert_eq!(
        code(core.simulator_profile(&me, &iphone(), &time(5)).await),
        Err(ErrorCode::Conflict)
    );
    // The refusal leaves the other recording's mark.
    let removed = core
        .simulator_state()
        .profiling
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&iphone());
    assert!(removed);
    let leaks = SimProfileQuery {
        kind: SimProfileKind::Leaks,
        ..time(5)
    };
    let found = core
        .simulator_profile(&me, &iphone(), &leaks)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(found.tables[0].schema, "leaks");
    assert!(
        core.simulator_state()
            .profiling
            .lock()
            .is_ok_and(|p| p.is_empty()),
        "the mark ends with the recording"
    );
    // A research session only looks.
    let research = agent(&core, true).await;
    assert_eq!(
        code(core.simulator_profile(&research, &iphone(), &time(5)).await),
        Err(ErrorCode::Forbidden)
    );
    assert_eq!(sims.profiles.lock().map(|p| p.len()).unwrap_or(0), 2);
}
