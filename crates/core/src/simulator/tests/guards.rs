//! Guards against an agent's steps that go wrong (`docs/specs/ui-guards.md`):
//! a control that deletes is tapped only under its own name, and an app's
//! data is copied before an agent's run so the person can put it back.

use std::path::Path;

use serde_json::json;

use super::{IPHONE, agent, built, call, iphone};
use crate::AgentInput;
use crate::fakes::FakeSimulators;
use crate::protocol::simulator::{SimInput, SimulatorResponse};
use crate::protocol::{ErrorCode, Response};

const MAIL: &str = "com.example.mail";

fn data(sims: &FakeSimulators) -> Option<String> {
    sims.data
        .lock()
        .ok()
        .and_then(|d| d.get(&(iphone(), MAIL.to_owned())).cloned())
}

fn set_data(sims: &FakeSimulators, value: &str) {
    if let Ok(mut d) = sims.data.lock() {
        d.insert((iphone(), MAIL.to_owned()), value.to_owned());
    }
}

#[tokio::test]
async fn a_control_that_deletes_is_tapped_only_under_its_own_name() {
    let (core, _, sims) = built(&["App.xcodeproj/x"], FakeSimulators::mac(), None, None).await;
    let me = agent(&core, false).await;
    core.simulator_boot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    core.simulator_screenshot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let tap = |expect: Option<&str>| AgentInput::Tap {
        x: 4,
        y: 9,
        expect: expect.map(str::to_owned),
    };
    let taps = || sims.inputs.lock().map(|i| i.len()).unwrap_or_default();
    // "Delete unsent" under the point, where the agent meant one draft's Delete.
    if let Ok(mut label) = sims.label.lock() {
        *label = "Delete unsent".into();
    }
    for expect in [None, Some("Delete")] {
        let refused = core.simulator_input(&me, &iphone(), tap(expect)).await;
        let refused = refused.err().unwrap_or_else(|| panic!("{expect:?} tapped"));
        assert_eq!(refused.code, ErrorCode::Conflict);
        assert!(
            refused.message.starts_with("nothing was pressed"),
            "{}",
            refused.message
        );
    }
    assert_eq!(taps(), 0);
    core.simulator_input(&me, &iphone(), tap(Some("delete unsent")))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    // Any other control is tapped as before.
    if let Ok(mut label) = sims.label.lock() {
        *label = "Send".into();
    }
    core.simulator_input(&me, &iphone(), tap(None))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let inputs: Vec<SimInput> = sims
        .inputs
        .lock()
        .map(|i| i.iter().map(|(_, i)| i.clone()).collect())
        .unwrap_or_default();
    assert_eq!(inputs.len(), 2);
}

async fn saved(core: &crate::Core) -> Vec<(String, bool)> {
    let answer = call(
        core,
        json!({"method": "simulator.saved", "params": {"device": IPHONE}}),
    )
    .await;
    let Ok(Response::Simulator(SimulatorResponse::Saved(saved))) = answer else {
        panic!("{answer:?}");
    };
    saved
        .copies
        .into_iter()
        .map(|c| (c.id, c.before_restore))
        .collect()
}

async fn restore(core: &crate::Core, id: &str) -> Result<Response, ErrorCode> {
    call(
        core,
        json!({"method": "simulator.restore", "params": {"device": IPHONE, "bundle": MAIL, "id": id}}),
    )
    .await
}

#[tokio::test]
async fn an_apps_data_is_copied_before_an_agents_run_and_put_back_with_one_press() {
    let files = ["App.xcodeproj/x"];
    let data_dir = Path::new(crate::test_path!("/data"));
    let (core, _, sims) = built(&files, FakeSimulators::mac(), None, Some(data_dir)).await;
    let me = agent(&core, false).await;
    core.simulator_boot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    set_data(&sims, "98 drafts");
    core.simulator_launch(&me, &iphone(), MAIL)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    // Once a run: launching again copies nothing more.
    core.simulator_launch(&me, &iphone(), MAIL)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(saved(&core).await, [("1-run".to_owned(), false)]);
    // The agent's steps delete the drafts; the person presses Restore.
    set_data(&sims, "0 drafts");
    restore(&core, "1-run")
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(data(&sims).as_deref(), Some("98 drafts"));
    // What it replaced is a copy too: the restore is undone the same way.
    assert_eq!(
        saved(&core).await,
        [("2-undo".to_owned(), true), ("1-run".to_owned(), false)]
    );
    restore(&core, "2-undo")
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(data(&sims).as_deref(), Some("0 drafts"));
    assert_eq!(
        restore(&core, "9-run").await.err(),
        Some(ErrorCode::NotFound)
    );
    let bad = call(
        &core,
        json!({"method": "simulator.restore", "params": {"device": IPHONE, "bundle": "-x", "id": "1-run"}}),
    )
    .await;
    assert_eq!(bad.err(), Some(ErrorCode::BadRequest));
}

#[tokio::test]
async fn an_app_with_no_data_yet_is_copied_at_its_next_launch() {
    let files = ["App.xcodeproj/x"];
    let data_dir = Path::new(crate::test_path!("/data"));
    let (core, _, sims) = built(&files, FakeSimulators::mac(), None, Some(data_dir)).await;
    let me = agent(&core, false).await;
    core.simulator_boot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    // A first install has no data container: nothing to copy, the launch goes on.
    core.simulator_launch(&me, &iphone(), MAIL)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(saved(&core).await.is_empty());
    set_data(&sims, "1 draft");
    core.simulator_launch(&me, &iphone(), MAIL)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(saved(&core).await.len(), 1);
}
