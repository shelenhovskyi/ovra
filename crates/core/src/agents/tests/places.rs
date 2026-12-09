//! Builds past the computer's limit are turned back at `PreToolUse` and
//! go on once a place frees (`docs/specs/computer-limits.md`).

use super::*;
use crate::agents::BeforeTool;

#[tokio::test]
async fn a_build_past_the_limit_is_turned_back_until_the_running_one_ends() {
    let core = core_with(ScriptedAgent::new(vec![vec![Step::Say("hi")]]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;
    ok(
        &core,
        json!({"method": "computer.set", "params": {"builds": 1}}),
    )
    .await;
    let host = host(&core);
    let build = crate::fakes::tool("Bash", json!({"command": "cargo build"}));
    assert_eq!(
        host.before_tool(Some("a"), &build).await,
        BeforeTool::Proceed
    );
    match host.before_tool(Some("b"), &build).await {
        BeforeTool::Deny(why) => assert!(why.contains("waits for a build place"), "{why}"),
        other => panic!("ran past the limit: {other:?}"),
    }
    // A command that builds nothing is never held back.
    let ls = crate::fakes::tool("Bash", json!({"command": "ls"}));
    assert!(!matches!(
        host.before_tool(Some("c"), &ls).await,
        BeforeTool::Deny(_)
    ));

    host.message(AgentMessage::ToolResult {
        tool_use_id: "a".into(),
        output: String::new(),
        is_error: false,
        parent: None,
    });
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    assert_eq!(
        host.before_tool(Some("b2"), &build).await,
        BeforeTool::Proceed
    );
}

#[tokio::test]
async fn agents_never_delete_a_simulator_when_steered() {
    let core = core_with(ScriptedAgent::new(vec![vec![Step::Say("hi")]]));
    project(&core).await;
    crate::agents::change_settings(core.project_store(), |s| {
        s.sim_steer = true;
        Ok(())
    })
    .unwrap_or_else(|e| panic!("{e:?}"));
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;
    let delete = crate::fakes::tool(
        "Bash",
        json!({"command": "xcrun simctl delete A1B2C3D4-0000-4000-8000-000000000001"}),
    );
    match host(&core).before_tool(Some("a"), &delete).await {
        BeforeTool::Deny(why) => assert!(why.contains("Shut it down instead"), "{why}"),
        other => panic!("{other:?}"),
    }
}
