//! "Go back to here" in one agent's own copy (`docs/specs/rewind.md`).

use super::*;
use std::sync::atomic::Ordering;

fn back(session: &str, turn: u32) -> serde_json::Value {
    json!({"method": "agents.go_back", "params": {"session": session, "turn": turn}})
}

fn file(f: &Fx, dir: &str) -> Option<String> {
    f.wt.files(dir).get("a.rs").cloned()
}

/// Waits until the copy's item has the snapshot its second turn started from.
async fn until_snapshot(f: &Fx, rx: &mut broadcast::Receiver<Event>, session: &str) {
    while !reviews(&f.core)
        .await
        .iter()
        .any(|i| i.session.0 == session && i.last_step)
    {
        if Core::next_event(rx).await.is_none() {
            panic!("core closed");
        }
    }
}

#[tokio::test]
async fn a_copy_goes_back_whole_and_undo_puts_it_back() {
    let agent = ScriptedAgent::new(say());
    agent.points.store(true, Ordering::SeqCst);
    let f = fx_of(agent, None).await;
    let mut rx = f.core.subscribe();
    let solo = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "fix", "agent": "claude", "solo": true}});
    let Response::Orchestration(OrchestrationResponse::Task(task)) = ok(&f.core, solo).await else {
        panic!("no task");
    };
    let worker = &task.workers[0];
    let (s, dir) = (worker.session.0.as_str(), worker.worktree.as_str());
    until(&mut rx, s, AgentStatus::Idle).await;
    f.wt.put(dir, "a.rs", "two\n");
    let send = json!({"method": "agents.send", "params": {"session": s, "text": "more"}});
    ok(&f.core, send).await;
    until_snapshot(&f, &mut rx, s).await;
    until(&mut rx, s, AgentStatus::Idle).await;
    f.wt.put(dir, "a.rs", "three\n");

    let listed = json!({"method": "agents.checkpoints", "params": {"session": s}});
    let Response::Agents(AgentsResponse::Checkpoints(list)) = ok(&f.core, listed).await else {
        panic!("no checkpoints");
    };
    let turns: Vec<u32> = list.iter().map(|c| c.turn).collect();
    assert_eq!(turns, [2, 1]);

    ok(&f.core, back(s, 2)).await;
    assert_eq!(file(&f, dir).as_deref(), Some("two\n"));
    let undo = json!({"method": "agents.undo_go_back", "params": {"session": s}});
    ok(&f.core, undo).await;
    assert_eq!(file(&f, dir).as_deref(), Some("three\n"));
    // Turn 1 started from the copy's base.
    ok(&f.core, back(s, 1)).await;
    assert_eq!(file(&f, dir).as_deref(), Some("one\n"));
}

#[tokio::test]
async fn a_part_of_a_task_does_not_go_back() {
    let agent = ScriptedAgent::new(say());
    agent.points.store(true, Ordering::SeqCst);
    let f = fx_of(agent, None).await;
    let mut rx = f.core.subscribe();
    start_task(&f.core, 3).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, "w", "x", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, &worker.session.0, AgentStatus::Idle).await;
    let refused = call(&f.core, back(&worker.session.0, 1)).await;
    assert_eq!(code(refused), ErrorCode::BadRequest);
    // Nor its lead.
    assert_eq!(
        code(call(&f.core, back("s1", 1)).await),
        ErrorCode::BadRequest
    );
}
