//! Work a worker leaves running in the background: the task is not done,
//! nobody hears its turn ended and its changes cannot be kept, until that
//! work ends (`agents::background`).

use super::*;
use crate::agents::background::SETTLE;

/// The worker's first turn starts the tests in the background and ends.
fn tests_in_background() -> Vec<Vec<Step>> {
    vec![vec![
        Step::Background(&["Run the tests"]),
        Step::Say("The tests run in the background."),
    ]]
}

fn told_ended(transcript: &[AgentMessage]) -> bool {
    transcript.iter().any(|m| {
        matches!(m, AgentMessage::UserText { text, .. }
            if text.contains("Worker w") && text.contains("ended its turn"))
    })
}

#[tokio::test(start_paused = true)]
async fn a_turn_that_leaves_work_in_the_background_ends_the_task_only_with_it() {
    let f = fx(tests_in_background()).await;
    let mut rx = f.core.subscribe();
    start_task(&f.core, 3).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, "w", "x", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, "s2", AgentStatus::Idle).await;
    f.wt.put(&worker.worktree, "b.rs", "new\n");

    let list = ok(
        &f.core,
        json!({"method": "agents.list", "params": {"project": "p1"}}),
    )
    .await;
    let Response::Agents(AgentsResponse::List(list)) = list else {
        panic!("not a list");
    };
    let s2 = list.iter().find(|s| s.id == sid("s2"));
    let jobs = s2.map(|s| s.background.clone()).unwrap_or_default();
    assert_eq!(jobs.len(), 1, "{jobs:?}");
    assert_eq!(jobs[0].description, "Run the tests");
    let output = ok(
        &f.core,
        json!({"method": "agents.background_output", "params": {"session": "s2", "job": "Run the tests"}}),
    )
    .await;
    assert!(
        matches!(output, Response::Agents(AgentsResponse::BackgroundOutput(o)) if o.output == "output of Run the tests")
    );

    // Its turn ended, but the tests still run: the coordinator hears
    // nothing, and the changes cannot be kept yet.
    tokio::time::sleep(SETTLE * 2).await;
    assert!(!told_ended(&transcript(&f.core, "s1").await));
    let item = f
        .core
        .request_review(&caller("s2", ToolRole::Worker), None, "done")
        .await;
    let id = item.unwrap_or_else(|e| panic!("{e}")).id;
    let approve = approval(&f.core, &id.0, json!(null)).await;
    let err = call(&f.core, approve.clone()).await.err();
    assert_eq!(err.map(|e| e.code), Some(ErrorCode::Conflict));

    // The person stops the tests; the agent does not go on by itself, so
    // the ended turn counts after a moment.
    ok(
        &f.core,
        json!({"method": "agents.stop_background", "params": {"session": "s2", "job": "Run the tests"}}),
    )
    .await;
    assert!(!told_ended(&transcript(&f.core, "s1").await));
    tokio::time::sleep(SETTLE * 2).await;
    assert!(told_ended(&transcript(&f.core, "s1").await));
    ok(&f.core, approve).await;
}

#[tokio::test(start_paused = true)]
async fn a_long_run_of_an_ended_worker_blocks_its_keep_and_stops_with_its_discard() {
    let f = fx(vec![vec![]]).await;
    let mut rx = f.core.subscribe();
    start_task(&f.core, 3).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, "w", "x", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, "s2", AgentStatus::Idle).await;
    f.wt.put(&worker.worktree, "b.rs", "new\n");
    let me = caller("s2", ToolRole::Worker);
    let run = {
        let core = f.core.clone();
        let me = me.clone();
        tokio::spawn(async move { core.run_long(&me, "make test", "Run the tests").await })
    };
    let id = loop {
        if let Some(Event::Permissions(PermissionsEvent::Requested(r))) =
            Core::next_event(&mut rx).await
        {
            break r.id.0;
        }
    };
    ok(
        &f.core,
        json!({"method": "permissions.answer", "params": {"id": id, "decision": "allow"}}),
    )
    .await;
    run.await
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|e| panic!("{e}"));
    let item = f.core.request_review(&me, None, "done").await;
    let item = item.unwrap_or_else(|e| panic!("{e}")).id;
    // Its process ends; the run goes on and may still write.
    AgentHost::new(
        sid("s2"),
        ProjectId("p1".into()),
        f.core.inner_sessions(),
        f.core.sink(),
    )
    .status(AgentStatus::Failed {
        message: "the agent process exited".into(),
    });
    let approve = approval(&f.core, &item.0, json!(null)).await;
    let err = call(&f.core, approve).await.err();
    assert_eq!(err.map(|e| e.code), Some(ErrorCode::Conflict));

    let started = f.agent.started.lock().map(|s| s.len()).unwrap_or(0);
    ok(
        &f.core,
        json!({"method": "review.reject", "params": {"id": item.0}}),
    )
    .await;
    tokio::time::sleep(SETTLE).await;
    let stopped = f.runs.stopped.lock().map(|s| s.clone()).unwrap_or_default();
    assert_eq!(stopped, ["ovra-run-1"]);
    // Its end wakes nobody.
    assert_eq!(
        f.agent.started.lock().map(|s| s.len()).unwrap_or(0),
        started
    );
}
