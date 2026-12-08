//! A picture in a tool's result is kept with the session's screenshots,
//! and the transcript holds only `{"shot":N}` (owner, 2026-12-08).

use super::*;
use crate::protocol::agents::RESULT_IMAGE;

#[tokio::test]
async fn a_picture_the_agent_read_is_kept_and_named_by_its_shot() {
    let core = core_with(ScriptedAgent::default());
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("x")).await;
    until(&mut rx, AgentStatus::Idle).await;
    let host = host(&core);
    // A PNG's first bytes; then no base64 at all; then bytes that are no picture.
    host.message(AgentMessage::ToolResult {
        tool_use_id: "t1".into(),
        output: format!("before\n{RESULT_IMAGE}iVBORw0KGgo=\n{RESULT_IMAGE}%%\n{RESULT_IMAGE}aGk="),
        is_error: false,
        parent: None,
    });
    let output = transcript(&core)
        .await
        .into_iter()
        .find_map(|m| match m {
            AgentMessage::ToolResult { output, .. } => Some(output),
            _ => None,
        })
        .unwrap_or_default();
    let id: u64 = output
        .lines()
        .nth(1)
        .and_then(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .and_then(|v| v["shot"].as_u64())
        .unwrap_or_else(|| panic!("no shot in {output:?}"));
    assert_eq!(
        output,
        format!("before\n{{\"shot\":{id}}}\n[image]\n[image]")
    );
    let shot = ok(
        &core,
        json!({"method": "browser.shot", "params": {"session": "s1", "id": id}}),
    )
    .await;
    assert_eq!(
        serde_json::to_value(shot).unwrap_or_default()["data"]["png"],
        "iVBORw0KGgo="
    );
    // Reviews lists the screenshots it took, not what it looked at.
    let listed = ok(
        &core,
        json!({"method": "browser.shots", "params": {"session": "s1"}}),
    )
    .await;
    assert_eq!(
        serde_json::to_value(listed).unwrap_or_default()["data"],
        json!([])
    );
}
