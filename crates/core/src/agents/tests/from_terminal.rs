//! Conversations from a terminal (`docs/specs/terminal-sessions.md`).

use super::*;
use crate::protocol::agents::TerminalConversation;
use crate::protocol::terminals::TermSize;

fn conversation(id: &str, title: &str) -> TerminalConversation {
    TerminalConversation {
        id: id.to_owned(),
        title: title.to_owned(),
        active_ms: 1_700_000_000_000,
    }
}

fn setup() -> (Core, Arc<ScriptedAgent>, Arc<EchoTerminals>) {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("Done.")]]));
    let terminals = Arc::new(EchoTerminals::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .terminals(terminals.clone())
        .agents(agent.clone())
        .build();
    (core, agent, terminals)
}

async fn listed(core: &Core) -> Vec<String> {
    let list = json!({"method": "agents.from_terminal", "params": {"project": "p1"}});
    match ok(core, list).await {
        Response::Agents(AgentsResponse::FromTerminal(found)) => {
            found.into_iter().map(|c| c.id).collect()
        }
        other => panic!("unexpected {other:?}"),
    }
}

fn take(id: &str) -> serde_json::Value {
    json!({"method": "agents.take_from_terminal", "params": {"project": "p1", "id": id}})
}

fn in_terminal(session: &str) -> serde_json::Value {
    json!({"method": "agents.continue_in_terminal",
        "params": {"session": session, "size": {"cols": 80, "rows": 24}}})
}

#[tokio::test]
async fn the_list_leaves_out_conversations_ovra_started() {
    let (core, agent, _) = setup();
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;
    *agent.conversations.lock().expect("test setup") = vec![
        conversation("scripted-s1", "go"),
        conversation("c-1", "Fix the build"),
    ];
    assert_eq!(listed(&core).await, ["c-1"]);
}

#[tokio::test]
async fn a_taken_conversation_is_a_stopped_task_that_continues_it() {
    let (core, agent, _) = setup();
    project(&core).await;
    *agent.conversations.lock().expect("test setup") =
        vec![conversation("c-1", "Fix the build. Then more")];

    let Response::Agents(AgentsResponse::Session(info)) = ok(&core, take("c-1")).await else {
        panic!("expected a session");
    };
    assert_eq!(info.mode, SessionMode::Direct);
    assert_eq!(info.status, AgentStatus::Stopped);
    assert_eq!(info.title, "Fix the build");
    assert!(info.resumable && info.named);
    assert_eq!(
        transcript(&core).await,
        [AgentMessage::UserText {
            at_ms: None,
            text: super::super::from_terminal::TAKEN_NOTE.to_owned(),
            from: MessageFrom::Ovra,
        }]
    );
    // Taken once: it leaves the list, and taking it again answers the same task.
    assert!(listed(&core).await.is_empty());
    let Response::Agents(AgentsResponse::Session(again)) = ok(&core, take("c-1")).await else {
        panic!("expected a session");
    };
    assert_eq!(again.id, info.id);
    assert_eq!(sessions(&core).await.len(), 1);
    // Only a listed conversation can be taken: no other id reaches `--resume`.
    assert_eq!(code(&core, take("--help")).await, ErrorCode::NotFound);

    let mut rx = core.subscribe();
    let resume = json!({"method": "agents.resume", "params": {"session": "s1", "prompt": "go on"}});
    ok(&core, resume).await;
    until(&mut rx, AgentStatus::Idle).await;
    let started = agent.started.lock().expect("test setup");
    assert_eq!(started[0].resume.as_deref(), Some("c-1"));
    assert_eq!(started[0].mode, SessionMode::Direct);
    assert_eq!(
        started[0].cwd,
        std::path::PathBuf::from(crate::test_path!("/work/a"))
    );
}

#[tokio::test]
async fn a_stopped_task_continues_in_a_terminal_in_its_folder() {
    let (core, agent, terminals) = setup();
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;
    assert_eq!(code(&core, in_terminal("s1")).await, ErrorCode::Conflict);
    assert_eq!(code(&core, in_terminal("s9")).await, ErrorCode::NotFound);

    ok(
        &core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Stopped).await;
    let Response::Agents(AgentsResponse::InTerminal { terminal }) =
        ok(&core, in_terminal("s1")).await
    else {
        panic!("expected a terminal");
    };
    let commands = terminals.commands.lock().expect("test setup");
    assert_eq!(commands[0].0, terminal);
    assert_eq!(
        commands[0].1.cwd,
        std::path::PathBuf::from(crate::test_path!("/work/a"))
    );
    let asked = agent.resume_commands.lock().expect("test setup");
    assert_eq!(asked[0].id, "scripted-s1");
    // An untrusted project's own agent settings do not load there.
    assert!(!asked[0].trusted);
    assert_eq!(
        terminals.open_terminals()[0].2,
        TermSize { cols: 80, rows: 24 }
    );
}

#[tokio::test]
async fn a_terminal_in_the_main_checkout_waits_for_its_writer() {
    let (core, _, terminals) = setup();
    project(&core).await;
    let mut rx = core.subscribe();
    let research = json!({"method": "agents.start", "params": {
        "project": "p1", "agent": "claude", "mode": "research", "prompt": "look"}});
    ok(&core, research).await;
    until(&mut rx, AgentStatus::Idle).await;
    ok(
        &core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Stopped).await;
    ok(&core, start("write")).await;
    until(&mut rx, AgentStatus::Idle).await;
    // A direct agent at work writes the main checkout: a research task's terminal waits too.
    let writer = crate::agents::AgentHost::new(
        crate::protocol::agents::SessionId("s2".into()),
        crate::protocol::projects::ProjectId("p1".into()),
        core.inner_sessions(),
        core.sink(),
    );
    writer.status(AgentStatus::Working);
    assert_eq!(code(&core, in_terminal("s1")).await, ErrorCode::Conflict);
    assert!(terminals.open_terminals().is_empty());
}
