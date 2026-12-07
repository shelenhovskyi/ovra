use std::sync::Arc;

use ovra_core::fakes::{FakeDebuggers, MemoryFs, MemoryProjects, ScriptedAgent, Step};
use ovra_core::protocol::Request;
use ovra_core::services::ToolRole;
use serde_json::json;

use super::{ROOT, caller, tool};

#[tokio::test]
async fn debug_continue_with_step_stop_ends_debugging_and_an_unknown_step_is_refused() {
    let core = ovra_core::Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(Arc::new(MemoryFs::default()))
        .agents(Arc::new(ScriptedAgent::new(vec![vec![Step::Say("on it")]])))
        .debuggers(Arc::new(FakeDebuggers::default()))
        .build();
    for request in [
        json!({"method": "projects.add", "params": {"root": ROOT}}),
        json!({"method": "agents.start", "params": {
            "project": "p1", "agent": "claude", "mode": "direct", "prompt": "look"}}),
    ] {
        let request: Request = serde_json::from_value(request).unwrap_or_else(|e| panic!("{e}"));
        core.handle(request).await.unwrap_or_else(|e| panic!("{e}"));
    }
    let worker = || caller(ToolRole::Worker);
    // "stop" goes to the stop, which names no way to start again.
    let (text, error) = tool(&core, worker(), "debug_continue", json!({"step": "stop"})).await;
    assert!(
        error && text.contains("nothing is being debugged"),
        "{text}"
    );
    assert!(!text.contains("debug_start"), "{text}");
    // Running on says how to start.
    let (text, error) = tool(&core, worker(), "debug_continue", json!({})).await;
    assert!(error && text.contains("debug_start"), "{text}");
    let (text, error) = tool(&core, worker(), "debug_continue", json!({"step": "jump"})).await;
    assert!(error && text.contains("over, into, out or stop"), "{text}");
    let (text, error) = tool(&core, worker(), "debug_stop", json!({})).await;
    assert!(error && text.contains("unknown tool"), "{text}");
    let (text, error) = tool(
        &core,
        caller(ToolRole::Coordinator),
        "debug_continue",
        json!({"step": "stop"}),
    )
    .await;
    assert!(error && text.contains("unknown tool"), "{text}");
}
