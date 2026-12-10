//! "Go back to here" sets the conversation back too (`docs/specs/rewind.md`).

use super::*;
use std::sync::atomic::Ordering;

/// A research session (no files) whose agent reports where its
/// conversation stands, after two turns.
async fn two_turns() -> (Core, Arc<ScriptedAgent>, broadcast::Receiver<Event>) {
    let agent = Arc::new(ScriptedAgent::new(vec![
        vec![Step::Say("one")],
        vec![Step::Say("two")],
        vec![Step::Say("three")],
    ]));
    agent.points.store(true, Ordering::SeqCst);
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, research("first")).await;
    until(&mut rx, AgentStatus::Idle).await;
    ok(&core, send("second")).await;
    until(&mut rx, AgentStatus::Idle).await;
    (core, agent, rx)
}

fn send(text: &str) -> serde_json::Value {
    json!({"method": "agents.send", "params": {"session": "s1", "text": text}})
}

fn back(turn: u32) -> serde_json::Value {
    json!({"method": "agents.go_back", "params": {"session": "s1", "turn": turn}})
}

/// `(resume, resume_at)` of every launch.
fn launches(agent: &ScriptedAgent) -> Vec<(Option<String>, Option<String>)> {
    let started = agent.started.lock().map(|s| s.clone()).unwrap_or_default();
    started
        .into_iter()
        .map(|s| (s.resume, s.resume_at))
        .collect()
}

fn some(a: &str, b: &str) -> (Option<String>, Option<String>) {
    (Some(a.to_owned()), Some(b.to_owned()))
}

#[tokio::test]
async fn the_next_message_continues_a_copy_of_the_conversation_from_before_that_turn() {
    let (core, agent, mut rx) = two_turns().await;
    let listed = match ok(
        &core,
        json!({"method": "agents.checkpoints", "params": {"session": "s1"}}),
    )
    .await
    {
        Response::Agents(AgentsResponse::Checkpoints(list)) => list,
        other => panic!("unexpected {other:?}"),
    };
    let listed: Vec<_> = listed
        .iter()
        .map(|c| (c.turn, c.message.as_str()))
        .collect();
    assert_eq!(listed, [(2, "second"), (1, "first")]);

    ok(&core, back(2)).await;
    let info = &sessions(&core).await[0];
    assert_eq!((info.undone_from, info.can_undo_go_back), (Some(2), true));
    ok(&core, send("second, better")).await;
    until(&mut rx, AgentStatus::Idle).await;
    // Started again: a branch of the first run's conversation at the end
    // of turn 1, which stays whole.
    let first = "scripted-s1";
    assert_eq!(
        launches(&agent),
        [(None, None), some(first, "scripted-s1#1")]
    );
    let said: Vec<_> = transcript(&core)
        .await
        .into_iter()
        .filter_map(|m| match m {
            AgentMessage::UserText { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    // The person's words alone: the agent remembers nothing to explain.
    assert_eq!(said, ["first", "second", "second, better"]);

    // Its next go-back goes on from the branch's own turn.
    ok(&core, send("fourth")).await;
    until(&mut rx, AgentStatus::Idle).await;
    ok(&core, back(4)).await;
    ok(&core, send("fourth, better")).await;
    until(&mut rx, AgentStatus::Idle).await;
    let branch = "scripted-s1@scripted-s1#1";
    assert_eq!(launches(&agent)[2], some(branch, &format!("{branch}#1")));
}

#[tokio::test]
async fn undo_keeps_the_conversation_as_it_was_and_turn_one_starts_anew() {
    let (core, agent, mut rx) = two_turns().await;
    ok(&core, back(1)).await;
    ok(
        &core,
        json!({"method": "agents.undo_go_back", "params": {"session": "s1"}}),
    )
    .await;
    let info = &sessions(&core).await[0];
    assert_eq!((info.undone_from, info.can_undo_go_back), (None, false));
    ok(&core, send("third")).await;
    until(&mut rx, AgentStatus::Idle).await;
    // The same process took it.
    assert_eq!(launches(&agent).len(), 1);

    ok(&core, back(1)).await;
    ok(&core, send("from the top")).await;
    until(&mut rx, AgentStatus::Idle).await;
    assert_eq!(launches(&agent)[1], (None, None));
}

#[tokio::test]
async fn a_conversation_without_points_is_not_set_back() {
    let core = core_with(ScriptedAgent::new(vec![vec![Step::Say("one")]]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, research("first")).await;
    until(&mut rx, AgentStatus::Idle).await;
    ok(&core, send("second")).await;
    until(&mut rx, AgentStatus::Idle).await;
    // Turn 1 starts anew, which needs no point; turn 2 does.
    assert_eq!(code(&core, back(2)).await, ErrorCode::Conflict);
    assert_eq!(code(&core, back(3)).await, ErrorCode::NotFound);
}

#[tokio::test]
async fn a_restart_keeps_the_go_back_for_the_next_run_and_its_undo() {
    let projects = Arc::new(MemoryProjects::default());
    let kept = Arc::new(MemorySessions::default());
    let agent = ScriptedAgent::new(vec![vec![Step::Say("one")], vec![Step::Say("two")]]);
    agent.points.store(true, Ordering::SeqCst);
    let first = restartable(agent, &projects, &kept);
    project(&first).await;
    let mut rx = first.subscribe();
    ok(&first, research("first")).await;
    until(&mut rx, AgentStatus::Idle).await;
    ok(&first, send("second")).await;
    until(&mut rx, AgentStatus::Idle).await;
    ok(&first, back(2)).await;
    drop(first);

    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("again")]]));
    let second = Core::builder("test")
        .projects(projects)
        .sessions(kept)
        .agents(agent.clone())
        .build();
    let info = &sessions(&second).await[0];
    assert_eq!((info.undone_from, info.can_undo_go_back), (Some(2), true));
    let mut rx = second.subscribe();
    let resume =
        json!({"method": "agents.resume", "params": {"session": "s1", "prompt": "better"}});
    ok(&second, resume).await;
    until(&mut rx, AgentStatus::Idle).await;
    assert_eq!(launches(&agent), [some("scripted-s1", "scripted-s1#1")]);
}
