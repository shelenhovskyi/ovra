use std::path::Path;
use std::sync::Arc;

use ovra_core::fakes::{FakeSimulators, MemoryFs, MemoryProjects, ScriptedAgent, Step};
use ovra_core::protocol::Request;
use ovra_core::protocol::simulator::{SimInput, SimKey};
use ovra_core::services::{IdeTools, ToolRole};
use serde_json::json;

use super::{ROOT, caller, parsed, tool};
use crate::IdeServer;

const IPHONE: &str = "A1B2C3D4-0000-4000-8000-000000000001";

/// An Xcode project with agent `s1`, on a fake Mac with one iPhone.
async fn mobile() -> (ovra_core::Core, Arc<FakeSimulators>) {
    let fs = Arc::new(MemoryFs::default());
    fs.put(Path::new(ROOT), "App.xcodeproj/project.pbxproj", "");
    let sims = Arc::new(FakeSimulators::mac());
    let core = ovra_core::Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(fs)
        .agents(Arc::new(ScriptedAgent::new(vec![vec![Step::Say("on it")]])))
        .simulators(sims.clone())
        .build();
    for request in [
        json!({"method": "projects.add", "params": {"root": ROOT}}),
        json!({"method": "agents.start", "params": {
            "project": "p1", "agent": "claude", "mode": "direct", "prompt": "look"}}),
    ] {
        let request: Request = serde_json::from_value(request).unwrap_or_else(|e| panic!("{e}"));
        core.handle(request).await.unwrap_or_else(|e| panic!("{e}"));
    }
    (core, sims)
}

#[tokio::test]
async fn an_agent_boots_looks_and_taps() {
    let (core, sims) = mobile().await;
    let me = || caller(ToolRole::Worker);
    let (listed, error) = tool(&core, me(), "simulator_list", json!({})).await;
    assert!(!error, "{listed}");
    assert_eq!(parsed(&listed)["devices"][0]["device_id"], IPHONE);
    assert_eq!(parsed(&listed)["devices"][0]["owner"], "free");
    let device = json!({"device_id": IPHONE});
    let (_, error) = tool(&core, me(), "simulator_boot", device.clone()).await;
    assert!(!error);
    let (listed, _) = tool(&core, me(), "simulator_list", json!({})).await;
    assert_eq!(
        parsed(&listed)["devices"][0]["owner"],
        "this_projects_agents"
    );

    let message = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "simulator_screenshot", "arguments": device}});
    let reply = IdeServer::new().handle(core.clone(), me(), message).await;
    let content = reply
        .map(|r| r["result"]["content"].clone())
        .unwrap_or_default();
    assert_eq!(content[0]["type"], "image");
    assert_eq!(
        parsed(content[1]["text"].as_str().unwrap_or("")),
        json!({"width": 9, "height": 19})
    );

    let tap = json!({"device_id": IPHONE, "x": 0, "y": 19});
    let (_, error) = tool(&core, me(), "simulator_tap", tap).await;
    assert!(!error);
    let typed = json!({"device_id": IPHONE, "text": "hi"});
    assert!(!tool(&core, me(), "simulator_type", typed).await.1);
    let key = json!({"device_id": IPHONE, "key": "backspace", "times": 2});
    assert!(!tool(&core, me(), "simulator_key", key).await.1);
    let enter = json!({"device_id": IPHONE, "key": "return"});
    assert!(!tool(&core, me(), "simulator_key", enter).await.1);
    let many = json!({"device_id": IPHONE, "key": "backspace", "times": 51});
    assert!(tool(&core, me(), "simulator_key", many).await.1);
    let unknown = json!({"device_id": IPHONE, "key": "power"});
    assert!(tool(&core, me(), "simulator_key", unknown).await.1);
    let inputs: Vec<SimInput> = sims
        .inputs
        .lock()
        .map(|i| i.iter().map(|(_, i)| i.clone()).collect())
        .unwrap_or_default();
    assert_eq!(
        inputs,
        [
            SimInput::Tap { x: 0, y: 10_000 },
            SimInput::Text { text: "hi".into() },
            SimInput::Key {
                key: SimKey::Backspace,
                times: 2
            },
            SimInput::Key {
                key: SimKey::Return,
                times: 1
            },
        ]
    );
    let (said, error) = tool(&core, me(), "simulator_shutdown", device).await;
    assert!(!error, "{said}");
    assert!(sims.found.lock().is_ok_and(|f| !f.devices[0].booted));
}

#[tokio::test]
async fn a_device_id_must_be_a_uuid() {
    let (core, _) = mobile().await;
    let (said, error) = tool(
        &core,
        caller(ToolRole::Worker),
        "simulator_home",
        json!({"device_id": "booted"}),
    )
    .await;
    assert!(error && said.contains("UUID"), "{said}");
}
