//! `agents.edit_sent` (`docs/specs/edit-message.md`).

use super::*;

fn edit(seq: u64, text: &str) -> serde_json::Value {
    json!({"method": "agents.edit_sent", "params": {"session": "s1", "seq": seq, "text": text}})
}

/// The transcript and the number of its first message.
async fn numbered(core: &Core) -> (Vec<AgentMessage>, u64) {
    match ok(
        core,
        json!({"method": "agents.transcript", "params": {"session": "s1"}}),
    )
    .await
    {
        Response::Agents(AgentsResponse::Transcript(t)) => {
            let first = t.seq + 1 - t.messages.len() as u64;
            (t.messages, first)
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn an_edit_joins_the_transcript_and_wakes_the_idle_agent_with_the_new_words() {
    let core = core_with(ScriptedAgent::new(vec![
        vec![Step::Say("Fixed the login.")],
        vec![Step::Say("Then the logout.")],
    ]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("Fix the login")).await;
    until(&mut rx, AgentStatus::Idle).await;
    let (messages, first) = numbered(&core).await;
    let asked = messages
        .iter()
        .position(|m| matches!(m, AgentMessage::UserText { text, .. } if text == "Fix the login"))
        .expect("the person's message");
    let seq = first + asked as u64;

    // The same words change nothing.
    ok(&core, edit(seq, "Fix the login\n")).await;
    assert!(
        !numbered(&core)
            .await
            .0
            .iter()
            .any(|m| matches!(m, AgentMessage::Edited { .. }))
    );

    ok(&core, edit(seq, "Fix the logout")).await;
    until(&mut rx, AgentStatus::Idle).await;
    let (messages, first) = numbered(&core).await;
    let at = messages
        .iter()
        .position(|m| matches!(m, AgentMessage::Edited { .. }))
        .expect("an edit entry");
    let AgentMessage::Edited { back, text } = &messages[at] else {
        unreachable!()
    };
    assert_eq!(text, "Fix the logout");
    assert_eq!(first + at as u64 - u64::from(*back), seq);
    // The agent got the new words as Ovra's note, and answered them.
    let heard: Vec<_> = messages
        .iter()
        .filter_map(|m| match m {
            AgentMessage::UserText {
                text,
                from: MessageFrom::Ovra,
                ..
            } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(heard.len(), 1);
    assert!(heard[0].starts_with("The person edited their message «Fix the login»."));
    assert!(heard[0].contains("<edited>\nFix the logout\n</edited>"));
    assert!(matches!(
        messages.last(),
        Some(AgentMessage::TurnEnd { .. })
    ));
    assert!(messages.iter().any(
        |m| matches!(m, AgentMessage::AssistantText { text, .. } if text == "Then the logout.")
    ));

    // Only the person's own message takes an edit.
    let said = first
        + messages
            .iter()
            .position(|m| matches!(m, AgentMessage::AssistantText { .. }))
            .expect("an answer") as u64;
    assert_eq!(code(&core, edit(said, "no")).await, ErrorCode::BadRequest);
    assert_eq!(code(&core, edit(999, "no")).await, ErrorCode::NotFound);
    assert_eq!(code(&core, edit(seq, "  ")).await, ErrorCode::BadRequest);
}

#[tokio::test]
async fn a_stopped_agent_hears_of_an_edit_with_its_next_message() {
    let core = core_with(ScriptedAgent::new(vec![
        vec![Step::Say("one")],
        vec![Step::Say("two")],
    ]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("Fix the login")).await;
    until(&mut rx, AgentStatus::Idle).await;
    ok(
        &core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Stopped).await;
    let (messages, first) = numbered(&core).await;
    let seq = first
        + messages
            .iter()
            .position(|m| matches!(m, AgentMessage::UserText { .. }))
            .expect("the person's message") as u64;
    ok(&core, edit(seq, "Fix the logout")).await;
    assert_eq!(sessions(&core).await[0].status, AgentStatus::Stopped);
    assert!(!numbered(&core).await.0.iter().any(|m| matches!(
        m,
        AgentMessage::UserText {
            from: MessageFrom::Ovra,
            ..
        }
    )));
}
