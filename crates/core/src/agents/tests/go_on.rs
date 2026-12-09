//! `agents.go_on`: the person takes back a stop (the Undo of "Stop all").

use super::*;

#[tokio::test]
async fn a_stop_taken_back_goes_on_with_ovra_s_note() {
    let core = core_with(ScriptedAgent::new(vec![
        vec![Step::Say("one")],
        vec![Step::Say("two")],
    ]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;
    ok(
        &core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Stopped).await;

    let go_on = json!({"method": "agents.go_on", "params": {"sessions": ["s1"]}});
    match ok(&core, go_on).await {
        Response::Agents(AgentsResponse::Resumed { resumed, left }) => {
            assert_eq!(
                resumed.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(),
                ["s1"]
            );
            assert!(left.is_empty(), "{left:?}");
        }
        other => panic!("unexpected {other:?}"),
    }
    until(&mut rx, AgentStatus::Idle).await;
    let said: Vec<(String, MessageFrom)> = transcript(&core)
        .await
        .into_iter()
        .filter_map(|m| match m {
            AgentMessage::UserText { text, from, .. } => Some((text, from)),
            _ => None,
        })
        .collect();
    assert_eq!(said.len(), 2, "{said:?}");
    assert_eq!(said[1].1, MessageFrom::Ovra);
    assert!(said[1].0.contains("took the stop back"));
}
