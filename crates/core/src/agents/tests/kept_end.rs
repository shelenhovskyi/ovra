//! Memory keeps only a transcript's end; the store has the rest.

use super::*;
use crate::protocol::agents::{MessageFrom, SessionId};

fn said(text: String) -> AgentMessage {
    AgentMessage::AssistantText {
        at_ms: None,
        text,
        parent: None,
    }
}

#[tokio::test]
async fn after_a_restart_the_rest_is_read_from_the_store() {
    let projects = Arc::new(MemoryProjects::default());
    let store = Arc::new(MemorySessions::default());
    let core = restartable(ScriptedAgent::default(), &projects, &store);
    project(&core).await;
    ok(&core, start("Fix the walrus bug")).await;
    let host = host(&core);
    let more = crate::agents::transcript::KEPT * 2;
    for n in 0..more {
        host.message(said(format!("step {n}")));
    }
    // A new turn lets the first one go from memory.
    host.message(AgentMessage::UserText {
        at_ms: None,
        text: "And the tests".into(),
        from: MessageFrom::Person,
    });
    host.message(said("Done".into()));
    drop(core);

    let core = restartable(ScriptedAgent::default(), &projects, &store);
    let kept = core
        .inner_sessions()
        .find(&SessionId("s1".into()), |s| s.transcript().len())
        .expect("kept");
    assert_eq!(kept, crate::agents::transcript::KEPT);
    // The whole transcript, from the person's first message on.
    let all = transcript(&core).await;
    assert_eq!(all.len(), more + 3);
    assert!(matches!(&all[0], AgentMessage::UserText { text, .. } if text == "Fix the walrus bug"));
    assert_eq!(all[1], said("step 0".into()));
    // History finds words only the store still has.
    assert_eq!(history(&core, "3", None).await, ["s1: step 3"]);
}
