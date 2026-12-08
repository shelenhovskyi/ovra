//! `agents.react` and the `react` tool (`docs/specs/reactions.md`).

use super::*;
use crate::protocol::agents::{ReactedBy, SessionId};

/// The transcript and the number of its last message.
async fn numbered(core: &Core) -> (Vec<AgentMessage>, u64) {
    match ok(
        core,
        json!({"method": "agents.transcript", "params": {"session": "s1"}}),
    )
    .await
    {
        Response::Agents(AgentsResponse::Transcript(t)) => (t.messages, t.seq),
        other => panic!("unexpected {other:?}"),
    }
}

/// The number of the agent's message `text`.
async fn seq_of(core: &Core, text: &str) -> u64 {
    let (messages, seq) = numbered(core).await;
    let at = messages
        .iter()
        .position(|m| matches!(m, AgentMessage::AssistantText { text: t, .. } if t == text))
        .unwrap_or_else(|| panic!("no message {text}"));
    seq + 1 - messages.len() as u64 + at as u64
}

fn react(seq: u64, emoji: &str, on: bool) -> serde_json::Value {
    json!({"method": "agents.react", "params": {
        "session": "s1", "seq": seq, "emoji": emoji, "on": on}})
}

/// Ovra's notes the agent got, in order.
async fn notes(core: &Core) -> Vec<String> {
    transcript(core)
        .await
        .into_iter()
        .filter_map(|m| match m {
            AgentMessage::UserText {
                text,
                from: MessageFrom::Ovra,
                ..
            } => Some(text),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn the_agent_hears_of_a_reaction_with_its_next_message_and_a_yes_wakes_it() {
    let core = core_with(ScriptedAgent::new(vec![
        vec![Step::Say("Done. I suggest also a dark theme.")],
        vec![Step::Say("two")],
        vec![Step::Say("three")],
    ]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;

    // A heart on its latest answer only waits for the next message.
    let first = seq_of(&core, "Done. I suggest also a dark theme.").await;
    ok(&core, react(first, "❤️", true)).await;
    // Twice is once.
    ok(&core, react(first, "❤️", true)).await;
    let (messages, _) = numbered(&core).await;
    let reacted: Vec<_> = messages
        .iter()
        .filter(|m| matches!(m, AgentMessage::Reacted { .. }))
        .collect();
    assert_eq!(reacted.len(), 1);
    assert!(matches!(
        reacted[0],
        AgentMessage::Reacted { by: ReactedBy::Person, off: false, back, .. } if *back == 2
    ));
    assert_eq!(sessions(&core).await[0].status, AgentStatus::Idle);
    ok(
        &core,
        json!({"method": "agents.send", "params": {"session": "s1", "text": "more"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Idle).await;
    assert_eq!(
        notes(&core).await,
        ["The person reacted ❤️ to your message: «Done. I suggest also a dark theme.»"]
    );

    // Taken back before it was heard of: nothing reaches the agent.
    let two = seq_of(&core, "two").await;
    ok(&core, react(first, "🤔", true)).await;
    ok(&core, react(first, "🤔", false)).await;
    // A 👍 on its latest answer is a yes that wakes it.
    ok(&core, react(two, "👍", true)).await;
    until(&mut rx, AgentStatus::Idle).await;
    let heard = notes(&core).await;
    assert_eq!(heard.len(), 2);
    assert!(heard[1].starts_with("The person reacted 👍 to your message: «two»."));
    assert!(heard[1].contains("means yes"));
    // The same 👍 on an older answer is only a note.
    let first_again = seq_of(&core, "Done. I suggest also a dark theme.").await;
    assert_eq!(first_again, first);
    ok(&core, react(first, "👍", true)).await;
    assert_eq!(sessions(&core).await[0].status, AgentStatus::Idle);

    // Only the agent's text takes one, and only an emoji.
    assert_eq!(
        code(&core, react(1, "👍", true)).await,
        ErrorCode::BadRequest
    );
    assert_eq!(
        code(&core, react(two, "ok", true)).await,
        ErrorCode::BadRequest
    );
    assert_eq!(
        code(&core, react(999, "👍", true)).await,
        ErrorCode::NotFound
    );
}

#[tokio::test]
async fn the_agent_reacts_to_the_latest_message_it_got_once() {
    let core = core_with(ScriptedAgent::new(vec![vec![Step::Say("one")]]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("Fix the login")).await;
    until(&mut rx, AgentStatus::Idle).await;
    let session = SessionId("s1".into());
    let sessions = core.inner_sessions();
    let react = |emoji: &str, words: Option<&str>| {
        crate::agents::reactions::agent(&sessions, &core.sink(), &session, emoji, words)
    };
    assert!(react("👀", None).is_ok());
    assert!(react("👀", Some("login")).is_ok());
    assert_eq!(
        react("👀", Some("nowhere")).map_err(|e| e.code),
        Err(ErrorCode::NotFound)
    );
    assert_eq!(
        react("yes", None).map_err(|e| e.code),
        Err(ErrorCode::BadRequest)
    );
    let messages = transcript(&core).await;
    let reacted: Vec<_> = messages
        .iter()
        .enumerate()
        .filter_map(|(i, m)| match m {
            AgentMessage::Reacted {
                back, by, emoji, ..
            } => Some((i - *back as usize, *by, emoji.clone())),
            _ => None,
        })
        .collect();
    let asked = messages
        .iter()
        .position(|m| matches!(m, AgentMessage::UserText { .. }))
        .unwrap_or(usize::MAX);
    assert_eq!(reacted, [(asked, ReactedBy::Agent, "👀".to_owned())]);
}
