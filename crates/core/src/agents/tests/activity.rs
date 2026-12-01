//! `SessionInfo::activity`: the core says what a working session is doing,
//! so a card knows it without the transcript.

use super::*;
use crate::protocol::agents::Activity;

fn edit(id: &str) -> AgentMessage {
    AgentMessage::ToolUse {
        id: id.into(),
        name: "Edit".into(),
        input: json!({"file_path": "src/a.rs", "new_string": "long text"}),
        call: ToolCall {
            kind: ToolKind::Edit,
            paths: vec!["src/a.rs".into()],
            ..ToolCall::default()
        },
        parent: None,
    }
}

/// The next `agents.activity` or `agents.status`, as one line.
async fn next(rx: &mut broadcast::Receiver<Event>) -> String {
    let doing = |a: Option<Box<Activity>>| a.map(|a| format!("{} {:?}", a.name, a.call.paths));
    loop {
        match Core::next_event(rx).await {
            Some(Event::Agents(AgentsEvent::Activity { activity, .. })) => {
                return format!("activity: {:?}", doing(activity));
            }
            Some(Event::Agents(AgentsEvent::Status {
                status, activity, ..
            })) => return format!("status {status:?}: {:?}", doing(activity)),
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
}

#[tokio::test]
async fn a_working_session_says_what_it_is_doing_until_the_call_or_the_turn_ends() {
    let core = core_with(ScriptedAgent::default());
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("x")).await;
    until(&mut rx, AgentStatus::Idle).await;
    let host = host(&core);
    let listed = |core: Core| async move { sessions(&core).await[0].activity.clone() };
    let mut lines = Vec::new();

    host.status(AgentStatus::Working);
    lines.push(next(&mut rx).await);
    host.message(edit("t1"));
    lines.push(next(&mut rx).await);
    // A reload finds it in the list, without the call's input.
    let shown = listed(core.clone()).await;
    assert_eq!(
        serde_json::to_value(&shown).unwrap_or_default(),
        json!({"name": "Edit", "call": {"kind": "edit", "paths": ["src/a.rs"]}})
    );
    host.message(AgentMessage::ToolResult {
        tool_use_id: "t1".into(),
        output: String::new(),
        is_error: false,
        parent: None,
    });
    lines.push(next(&mut rx).await);
    assert_eq!(listed(core.clone()).await, None);

    // A turn that ends in the middle of a call: its status says so.
    host.message(edit("t2"));
    lines.push(next(&mut rx).await);
    host.status(AgentStatus::Idle);
    lines.push(next(&mut rx).await);
    assert_eq!(listed(core.clone()).await, None);
    insta::assert_snapshot!(lines.join("\n"), @r#"
    status Working: None
    activity: Some("Edit [\"src/a.rs\"]")
    activity: None
    activity: Some("Edit [\"src/a.rs\"]")
    status Idle: None
    "#);
}
