//! Work an agent leaves in the background, and what quitting Ovra would stop.

use super::*;

#[tokio::test]
async fn quitting_asks_while_an_agent_works_or_its_command_runs_in_the_background() {
    let core = core_with(ScriptedAgent::new(vec![vec![
        Step::Background(&["Run the tests"]),
        Step::Say("The tests run in the background."),
    ]]));
    project(&core).await;
    assert_eq!(core.quit_warning(), None);
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;
    assert_eq!(
        core.quit_warning().as_deref(),
        Some(
            "An agent is still working. Quitting stops them, with the commands they run in the background."
        )
    );

    ok(
        &core,
        json!({"method": "agents.stop_background", "params": {"session": "s1", "job": "Run the tests"}}),
    )
    .await;
    assert_eq!(sessions(&core).await[0].background, Vec::new());
    assert_eq!(core.quit_warning(), None);
    // Nothing runs any more: there is nothing to read or stop.
    let output = json!({"method": "agents.background_output", "params": {"session": "s1", "job": "Run the tests"}});
    assert_eq!(code(&core, output).await, ErrorCode::NotFound);
}
