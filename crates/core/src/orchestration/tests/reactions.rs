//! Reactions in split tasks and from the phone (`docs/specs/reactions.md`).

use super::*;

/// The number of `session`'s latest answer.
async fn latest_answer(core: &Core, session: &str) -> u64 {
    let response = ok(
        core,
        json!({"method": "agents.transcript", "params": {"session": session}}),
    )
    .await;
    let Response::Agents(crate::protocol::agents::AgentsResponse::Transcript(t)) = response else {
        panic!("unexpected {response:?}");
    };
    let at = t
        .messages
        .iter()
        .rposition(|m| matches!(m, AgentMessage::AssistantText { parent: None, .. }))
        .unwrap_or_else(|| panic!("no answer"));
    t.seq + 1 - t.messages.len() as u64 + at as u64
}

#[tokio::test]
async fn a_yes_to_a_part_never_wakes_it_and_its_react_tool_reaches_only_its_own_transcript() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    start_task(&f.core, 2).await;
    until(&mut rx, "s1", AgentStatus::Idle).await;
    let boss = caller("s1", ToolRole::Coordinator);
    f.core
        .spawn_agent(&boss, "fix-login", "fix the login", false)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, "s2", AgentStatus::Idle).await;

    // The part talks to its lead, not the person: a 👍 waits as a note.
    let seq = latest_answer(&f.core, "s2").await;
    ok(
        &f.core,
        json!({"method": "agents.react", "params": {
            "session": "s2", "seq": seq, "emoji": "👍", "on": true}}),
    )
    .await;
    let before = transcript(&f.core, "s2").await.len();
    let status = f.core.sessions().find(&sid("s2"), |s| s.info().status);
    assert_eq!(status.ok(), Some(AgentStatus::Idle));
    assert_eq!(transcript(&f.core, "s2").await.len(), before);

    // The part's own reaction lands on what its lead told it, in its own transcript.
    let part = caller("s2", ToolRole::Worker);
    assert!(f.core.react(&part, "👀", None).is_ok());
    let theirs = transcript(&f.core, "s2").await;
    assert!(matches!(
        theirs.last(),
        Some(AgentMessage::Reacted {
            by: crate::protocol::agents::ReactedBy::Agent,
            ..
        })
    ));
    assert!(
        !transcript(&f.core, "s1")
            .await
            .iter()
            .any(|m| matches!(m, AgentMessage::Reacted { .. }))
    );
    // A session the caller is not has nothing to react from.
    let stranger = caller("s9", ToolRole::Worker);
    assert_eq!(
        code(f.core.react(&stranger, "👀", None)),
        ErrorCode::NotFound
    );
}

#[test]
fn the_phone_may_react_both_ways() {
    let agents: Request = serde_json::from_value(json!({"method": "agents.react", "params": {
        "session": "s1", "seq": 1, "emoji": "👍", "on": true}}))
    .unwrap_or_else(|e| panic!("{e}"));
    let coordinator: Request =
        serde_json::from_value(json!({"method": "coordinator.react", "params": {
        "project": "p1", "id": 1, "emoji": "👍", "on": true}}))
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(crate::companion::allows(&agents));
    assert!(crate::companion::allows(&coordinator));
}
