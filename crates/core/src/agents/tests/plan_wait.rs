//! A turn that hit the plan's usage limit continues by itself once the
//! limit resets (`agents.plan_wait`).

use super::*;
use crate::agents::now_ms;
use crate::agents::plan_wait::{MARGIN_MS, NOTE};

const HOUR_MS: u64 = 3_600_000;

async fn wait_event(rx: &mut broadcast::Receiver<Event>) -> Option<u64> {
    loop {
        match Core::next_event(rx).await {
            Some(Event::Agents(AgentsEvent::PlanWait { until_ms, .. })) => return until_ms,
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
}

/// A session idle after its first turn, which then hit the limit.
async fn limited(core: &Core, rx: &mut broadcast::Receiver<Event>) -> u64 {
    project(core).await;
    ok(core, start("go")).await;
    until(rx, AgentStatus::Idle).await;
    let resets = now_ms() + HOUR_MS;
    host(core).message(AgentMessage::PlanLimit {
        resets_at_ms: resets,
        message: "You've hit your usage limit".into(),
    });
    assert_eq!(wait_event(rx).await, Some(resets + MARGIN_MS));
    assert_eq!(
        sessions(core).await[0].plan_wait_ms,
        Some(resets + MARGIN_MS)
    );
    resets
}

#[tokio::test(start_paused = true)]
async fn a_limited_session_continues_by_itself_once_the_limit_resets() {
    let core = core_with(ScriptedAgent::new(vec![vec![], vec![Step::Say("back")]]));
    let mut rx = core.subscribe();
    limited(&core, &mut rx).await;

    tokio::time::advance(std::time::Duration::from_millis(HOUR_MS + MARGIN_MS)).await;
    assert_eq!(wait_event(&mut rx).await, None);
    until(&mut rx, AgentStatus::Idle).await;
    let said = transcript(&core).await;
    assert!(said.contains(&AgentMessage::UserText {
        text: NOTE.into(),
        from: MessageFrom::Ovra,
    }));
    assert!(said.contains(&AgentMessage::AssistantText {
        text: "back".into(),
        parent: None,
    }));
    assert_eq!(sessions(&core).await[0].plan_wait_ms, None);
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_wait_sends_nothing_when_the_limit_resets() {
    let core = core_with(ScriptedAgent::new(vec![vec![], vec![Step::Say("back")]]));
    let mut rx = core.subscribe();
    limited(&core, &mut rx).await;

    ok(
        &core,
        json!({"method": "agents.cancel_plan_wait", "params": {"session": "s1"}}),
    )
    .await;
    assert_eq!(wait_event(&mut rx).await, None);
    tokio::time::advance(std::time::Duration::from_millis(HOUR_MS + MARGIN_MS)).await;
    tokio::task::yield_now().await;
    assert_eq!(sessions(&core).await[0].status, AgentStatus::Idle);
    assert!(!transcript(&core).await.iter().any(|m| matches!(
        m,
        AgentMessage::UserText { text, .. } if text == NOTE
    )));
}

#[tokio::test(start_paused = true)]
async fn the_persons_own_message_ends_the_wait() {
    let core = core_with(ScriptedAgent::new(vec![vec![], vec![Step::Say("ok")]]));
    let mut rx = core.subscribe();
    limited(&core, &mut rx).await;

    ok(
        &core,
        json!({"method": "agents.send", "params": {"session": "s1", "text": "try now"}}),
    )
    .await;
    assert_eq!(wait_event(&mut rx).await, None);
    until(&mut rx, AgentStatus::Idle).await;
    tokio::time::advance(std::time::Duration::from_millis(HOUR_MS + MARGIN_MS)).await;
    tokio::task::yield_now().await;
    let notes = transcript(&core)
        .await
        .iter()
        .filter(|m| matches!(m, AgentMessage::UserText { text, .. } if text == NOTE))
        .count();
    assert_eq!(notes, 0);
}

#[tokio::test(start_paused = true)]
async fn a_stopped_session_does_not_wait() {
    let core = core_with(ScriptedAgent::new(vec![vec![]]));
    let mut rx = core.subscribe();
    limited(&core, &mut rx).await;

    ok(
        &core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    assert_eq!(wait_event(&mut rx).await, None);
    assert_eq!(sessions(&core).await[0].plan_wait_ms, None);
}

#[tokio::test]
async fn a_wait_left_when_ovra_quit_is_offered_to_continue() {
    let projects = Arc::new(MemoryProjects::default());
    let kept = Arc::new(MemorySessions::default());
    let first = restartable(ScriptedAgent::new(vec![vec![]]), &projects, &kept);
    let mut rx = first.subscribe();
    limited(&first, &mut rx).await;
    drop(first);
    let second = restartable(ScriptedAgent::new(vec![]), &projects, &kept);
    let after = sessions(&second).await;
    assert!(after[0].interrupted);
    assert_eq!(after[0].plan_wait_ms, None);
}
