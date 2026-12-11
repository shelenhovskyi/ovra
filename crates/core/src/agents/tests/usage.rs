//! Usage displays: what fills the context, how much of the plan is used.

use super::*;
use crate::protocol::agents::{ContextPartKind, PlanWindow};

#[tokio::test]
async fn a_running_session_says_what_fills_its_context_and_how_much_of_the_plan_is_used() {
    let core = core_with(ScriptedAgent::new(vec![vec![Step::Say("hi")]]));
    project(&core).await;
    // Nothing runs yet: nobody can say.
    let plan = json!({"method": "agents.plan_usage", "params": {"account": "default"}});
    assert_eq!(code(&core, plan.clone()).await, ErrorCode::Unavailable);
    // Each account pays from its own plan: whose is asked is said.
    let whose = json!({"method": "agents.plan_usage", "params": {}});
    assert_eq!(code(&core, whose).await, ErrorCode::BadRequest);
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;

    let context = json!({"method": "agents.context", "params": {"session": "s1"}});
    let Response::Agents(AgentsResponse::Context(breakdown)) = ok(&core, context.clone()).await
    else {
        panic!("not a breakdown");
    };
    assert_eq!((breakdown.used, breakdown.window), (21_000, 200_000));
    let used: u64 = breakdown
        .parts
        .iter()
        .filter(|p| p.kind == ContextPartKind::Used)
        .map(|p| p.tokens)
        .sum();
    assert_eq!(used, breakdown.used);

    let five_hours = PlanWindow {
        name: "5 hours".into(),
        used_percent: 42,
        resets_at_ms: Some(1_795_000_000_000),
    };
    for params in [json!({"account": "default"}), json!({"session": "s1"})] {
        let Response::Agents(AgentsResponse::PlanUsage { windows }) = ok(
            &core,
            json!({"method": "agents.plan_usage", "params": params}),
        )
        .await
        else {
            panic!("not plan usage");
        };
        assert_eq!(windows[0], five_hours);
    }
    // Another account's plan is not this session's to tell.
    let work = json!({"method": "agents.plan_usage", "params": {"account": "account-1"}});
    assert_eq!(code(&core, work).await, ErrorCode::Unavailable);

    // An ended session is not asked.
    ok(
        &core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Stopped).await;
    assert_eq!(code(&core, context).await, ErrorCode::Conflict);
    assert_eq!(code(&core, plan).await, ErrorCode::Unavailable);
}
