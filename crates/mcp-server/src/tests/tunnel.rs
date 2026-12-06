use std::sync::Arc;

use ovra_core::fakes::{FakeTunnels, MemoryFs, MemoryProjects, ScriptedAgent, Step};
use ovra_core::protocol::Request;
use ovra_core::services::ToolRole;
use serde_json::json;

use super::{ROOT, caller, tool};

#[tokio::test]
async fn a_worker_opens_links_only_to_its_running_servers_and_a_coordinator_gets_no_tunnel_tools() {
    let tunnels = Arc::new(FakeTunnels::default());
    let core = ovra_core::Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(Arc::new(MemoryFs::default()))
        .agents(Arc::new(ScriptedAgent::new(vec![vec![Step::Say("on it")]])))
        .tunnels(tunnels.clone())
        .build();
    for request in [
        json!({"method": "projects.add", "params": {"root": ROOT}}),
        json!({"method": "agents.start", "params": {
            "project": "p1", "agent": "claude", "mode": "direct", "prompt": "look"}}),
    ] {
        let request: Request = serde_json::from_value(request).unwrap_or_else(|e| panic!("{e}"));
        core.handle(request).await.unwrap_or_else(|e| panic!("{e}"));
    }
    let (text, error) = tool(
        &core,
        caller(ToolRole::Worker),
        "tunnel_open",
        json!({"server": "web"}),
    )
    .await;
    assert!(error && text.contains("web is not running"), "{text}");
    let (text, error) = tool(
        &core,
        caller(ToolRole::Worker),
        "tunnel_close",
        json!({"server": "web"}),
    )
    .await;
    assert!(error && text.contains("no public link"), "{text}");
    let (text, error) = tool(
        &core,
        caller(ToolRole::Worker),
        "tunnel_open",
        json!({"port": 1}),
    )
    .await;
    assert!(error, "{text}");
    let (text, error) = tool(
        &core,
        caller(ToolRole::Coordinator),
        "tunnel_open",
        json!({"server": "web"}),
    )
    .await;
    assert!(error && text.contains("unknown tool"), "{text}");
    assert!(tunnels.open.lock().is_ok_and(|o| o.is_empty()));
}
