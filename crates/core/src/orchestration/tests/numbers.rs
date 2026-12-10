//! Each task's numbers (`stats.tasks`): counted as its lead works, kept
//! after the task is gone.

use super::*;

async fn numbers(core: &Core) -> Vec<crate::protocol::stats::TaskNumbers> {
    match ok(
        core,
        json!({"method": "stats.tasks", "params": {"project": "p1"}}),
    )
    .await
    {
        Response::Stats(crate::protocol::stats::StatsResponse::Tasks(all)) => all,
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn a_task_counts_its_agents_handoffs_and_rework_and_keeps_them_when_gone() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let task = start_task(&f.core, 3).await;
    until(&mut rx, "s1", AgentStatus::Idle).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, "w", "make it", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, "s2", AgentStatus::Idle).await;
    until(&mut rx, "s1", AgentStatus::Idle).await;
    let sent = f
        .core
        .send_message(&boss, &worker.session, "once more")
        .await;
    assert!(sent.is_ok(), "{sent:?}");
    until(&mut rx, "s2", AgentStatus::Idle).await;
    until(&mut rx, "s1", AgentStatus::Idle).await;

    let [n] = numbers(&f.core)
        .await
        .try_into()
        .unwrap_or_else(|v| panic!("{v:?}"));
    assert_eq!(n.task, task.id);
    assert_eq!(n.sessions, vec![sid("s1"), sid("s2")]);
    assert_eq!((n.solo, n.agents), (false, 1));
    assert_eq!((n.handoffs_down, n.rework, n.person_messages), (2, 1, 1));
    assert!(n.handoffs_up >= 2, "{n:?}");
    assert!(n.turns >= 4 && n.started_ms > 0, "{n:?}");

    // Sessions are forgotten past a limit, and the task with them.
    f.core.orchestration_state().lock().tasks.clear();
    assert_eq!(numbers(&f.core).await, vec![n.clone()], "its numbers stay");
    let store = crate::fakes::MemorySessions::default();
    let mut state = super::super::State::default();
    state.numbers.insert(n.task.clone(), n);
    super::super::saved::save(&store, &state, &mut super::super::saved::Written::default());
    let (back, _) = super::super::saved::load(&store);
    assert_eq!(back.numbers, state.numbers, "and are saved with the tasks");
}
