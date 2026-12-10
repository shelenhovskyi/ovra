//! A turn that hit the plan's usage limit continues by itself once the
//! limit resets (`agents.plan_wait`).

use super::*;
use crate::agents::now_ms;
use crate::agents::plan_wait::{MARGIN_MS, NOTE, RETRY_AFTER_MS, RETRY_NOTE};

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
        at_ms: None,
        text: NOTE.into(),
        from: MessageFrom::Ovra,
    }));
    assert!(said.contains(&AgentMessage::AssistantText {
        at_ms: None,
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

async fn retry_event(rx: &mut broadcast::Receiver<Event>) -> (Option<u64>, bool) {
    loop {
        match Core::next_event(rx).await {
            Some(Event::Agents(AgentsEvent::PlanWait {
                until_ms, retry, ..
            })) => return (until_ms, retry),
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
}

/// The idle session's turn ends in `error`, as the CLI reports one.
fn failed_turn(core: &Core, error: &str) {
    let host = host(core);
    host.message(AgentMessage::Error {
        message: error.into(),
    });
    host.message(AgentMessage::TurnEnd {
        usage: Default::default(),
        point: None,
    });
}

const BUSY: &str = "API Error: 529 {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\"}}";

/// Fails the idle session's turn with `BUSY` and checks that the retry it
/// announces ends `wait` after the failure. The core reads the wall clock
/// itself, which the paused test clock does not hold still, so its reading
/// can be a millisecond past the test's: the end is checked against the
/// clock read before the failure and after the event.
async fn busy_retry(core: &Core, rx: &mut broadcast::Receiver<Event>, wait: u64) {
    let before = now_ms();
    failed_turn(core, BUSY);
    let (until_ms, retry) = retry_event(rx).await;
    let after = now_ms();
    assert!(retry);
    let until_ms = until_ms.expect("a retry has an end");
    assert!(
        (before + wait..=after + wait).contains(&until_ms),
        "the retry ends at {until_ms}, not {wait} ms after the failure ({before}..={after})"
    );
}

#[tokio::test(start_paused = true)]
async fn a_turn_the_busy_service_failed_is_tried_again_by_itself() {
    let core = core_with(ScriptedAgent::new(vec![vec![], vec![Step::Say("back")]]));
    let mut rx = core.subscribe();
    project(&core).await;
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;

    busy_retry(&core, &mut rx, RETRY_AFTER_MS[0]).await;
    assert!(sessions(&core).await[0].wait_retry);

    tokio::time::advance(std::time::Duration::from_millis(RETRY_AFTER_MS[0])).await;
    assert_eq!(retry_event(&mut rx).await, (None, false));
    until(&mut rx, AgentStatus::Idle).await;
    let said = transcript(&core).await;
    assert!(said.contains(&AgentMessage::UserText {
        at_ms: None,
        text: RETRY_NOTE.into(),
        from: MessageFrom::Ovra,
    }));
    assert!(!sessions(&core).await[0].wait_retry);
}

#[tokio::test(start_paused = true)]
async fn tries_wait_longer_each_time_and_stop_after_the_last() {
    let core = core_with(ScriptedAgent::new(vec![vec![]]));
    let mut rx = core.subscribe();
    project(&core).await;
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;

    for wait in RETRY_AFTER_MS {
        busy_retry(&core, &mut rx, wait).await;
        // The person's Don't retry ends this wait; the next failure counts on.
        ok(
            &core,
            json!({"method": "agents.cancel_plan_wait", "params": {"session": "s1"}}),
        )
        .await;
        assert_eq!(retry_event(&mut rx).await, (None, false));
    }
    failed_turn(&core, BUSY);
    tokio::task::yield_now().await;
    assert_eq!(sessions(&core).await[0].plan_wait_ms, None);

    // A turn that ends well starts the count over.
    host(&core).message(AgentMessage::TurnEnd {
        usage: Default::default(),
        point: None,
    });
    failed_turn(&core, BUSY);
    assert!(retry_event(&mut rx).await.1);
}

#[tokio::test(start_paused = true)]
async fn an_error_the_person_must_act_on_is_not_tried_again() {
    let core = core_with(ScriptedAgent::new(vec![vec![]]));
    let mut rx = core.subscribe();
    project(&core).await;
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;

    failed_turn(
        &core,
        "API Error: 401 authentication_error: Invalid bearer token",
    );
    failed_turn(&core, "Prompt is too long");
    tokio::task::yield_now().await;
    assert_eq!(sessions(&core).await[0].plan_wait_ms, None);
}

#[test]
fn only_failures_that_pass_by_themselves_count() {
    use crate::agents::plan_wait::passing_failure;
    assert!(passing_failure("API Error: 529 Overloaded"));
    assert!(passing_failure("Request timed out"));
    assert!(passing_failure("API Error: Connection error."));
    assert!(!passing_failure("You've hit your usage limit"));
    assert!(!passing_failure("Not logged in · Please run /login"));
    assert!(!passing_failure("API Error: 500 billing"));
}
