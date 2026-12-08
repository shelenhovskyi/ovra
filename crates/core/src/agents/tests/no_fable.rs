//! A session on Fable whose plan runs no Fable goes on on Opus.

use super::*;
use crate::agents::no_fable::NOTE;

#[tokio::test]
async fn a_session_refused_fable_goes_on_on_opus() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![], vec![Step::Say("on opus")]]));
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    ok(
        &core,
        json!({"method": "agents.start", "params": {
            "project": "p1", "agent": "claude", "mode": "direct", "prompt": "Fix it",
            "model": "fable"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Idle).await;
    assert_eq!(lock_started(&agent, 0).level.model, Some(AgentModel::Fable));

    host(&core).message(AgentMessage::Error {
        message: "Fable 5 requires usage credits.".into(),
    });
    until(&mut rx, AgentStatus::Idle).await;

    let info = sessions(&core).await.remove(0);
    assert_eq!(info.model, Some(AgentModel::Opus));
    assert_eq!(
        agent
            .levels
            .lock()
            .ok()
            .and_then(|l| l.last().map(|l| l.model)),
        Some(Some(AgentModel::Opus))
    );
    let said = transcript(&core).await;
    assert!(said.contains(&AgentMessage::UserText {
        at_ms: None,
        text: NOTE.into(),
        from: MessageFrom::Ovra,
    }));
    assert!(said.contains(&AgentMessage::AssistantText {
        at_ms: None,
        text: "on opus".into(),
        parent: None,
    }));
    // Later Ultra work starts on Opus.
    assert!(
        core.orchestration_state()
            .no_fable()
            .load(std::sync::atomic::Ordering::Relaxed)
    );
}

#[tokio::test]
async fn another_error_leaves_fable_alone() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![]]));
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    ok(
        &core,
        json!({"method": "agents.start", "params": {
            "project": "p1", "agent": "claude", "mode": "direct", "prompt": "Fix it",
            "model": "fable"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Idle).await;
    host(&core).message(AgentMessage::Error {
        message: "The turn failed.".into(),
    });
    assert_eq!(sessions(&core).await[0].model, Some(AgentModel::Fable));
}
