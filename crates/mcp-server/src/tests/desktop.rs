use std::sync::Arc;

use ovra_core::fakes::{FakeDesktopApps, MemoryFs, MemoryProjects, ScriptedAgent, Step};
use ovra_core::protocol::Request;
use ovra_core::services::{DesktopAction, ToolRole};
use serde_json::json;

use super::{ROOT, caller, parsed, tool};

#[tokio::test]
async fn a_worker_drives_the_app_it_launched_and_a_coordinator_gets_no_desktop_tools() {
    let apps = Arc::new(FakeDesktopApps::default());
    let core = ovra_core::Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(Arc::new(MemoryFs::default()))
        .agents(Arc::new(ScriptedAgent::new(vec![vec![Step::Say("on it")]])))
        .desktop(apps.clone())
        .build();
    for request in [
        json!({"method": "projects.add", "params": {"root": ROOT}}),
        json!({"method": "agents.start", "params": {
            "project": "p1", "agent": "claude", "mode": "direct", "prompt": "look",
            "access": "bypass"}}),
    ] {
        let request: Request = serde_json::from_value(request).unwrap_or_else(|e| panic!("{e}"));
        core.handle(request).await.unwrap_or_else(|e| panic!("{e}"));
    }
    let worker = || caller(ToolRole::Worker);
    let (text, error) = tool(
        &core,
        worker(),
        "desktop_launch",
        json!({"command": ["dist/App"], "shell": true}),
    )
    .await;
    assert!(error, "unknown fields are refused: {text}");
    let (text, error) = tool(
        &core,
        worker(),
        "desktop_launch",
        json!({"command": ["dist/App"]}),
    )
    .await;
    assert!(!error, "{text}");
    let app = parsed(&text)["app"].as_str().unwrap_or_default().to_owned();
    let (text, error) = tool(&core, worker(), "desktop_snapshot", json!({"app": app})).await;
    assert!(!error && text.contains("[ref=e1]"), "{text}");
    let (_, error) = tool(
        &core,
        worker(),
        "desktop_click",
        json!({"app": app, "ref": "e1"}),
    )
    .await;
    assert!(!error);
    let (_, error) = tool(
        &core,
        worker(),
        "desktop_type",
        json!({"app": app, "text": "hi"}),
    )
    .await;
    assert!(!error);
    let (_, error) = tool(
        &core,
        worker(),
        "desktop_key",
        json!({"app": app, "key": "Enter"}),
    )
    .await;
    assert!(!error);
    let (_, error) = tool(&core, worker(), "desktop_screenshot", json!({"app": app})).await;
    assert!(!error);
    let (_, error) = tool(&core, worker(), "desktop_close", json!({"app": app})).await;
    assert!(!error);
    assert_eq!(
        apps.actions
            .lock()
            .map(|a| a.iter().map(|(_, act)| act.clone()).collect::<Vec<_>>())
            .unwrap_or_default(),
        [
            DesktopAction::Click {
                target: "e1".into()
            },
            DesktopAction::Type {
                target: None,
                text: "hi".into()
            },
            DesktopAction::Key {
                key: "Enter".into()
            },
        ]
    );
    let (text, error) = tool(
        &core,
        caller(ToolRole::Coordinator),
        "desktop_launch",
        json!({"command": ["dist/App"]}),
    )
    .await;
    assert!(error && text.contains("unknown tool"), "{text}");
}
