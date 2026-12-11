use std::sync::Arc;

use serde_json::json;
use tokio::sync::broadcast;

use crate::Core;
use crate::fakes::{EchoTerminals, MemoryFs, MemoryProjects, MemorySessions, ScriptedAgent, Step};
use crate::protocol::agents::{
    AgentMessage, AgentModel, AgentStatus, AgentsEvent, AgentsResponse, MessageFrom, SessionInfo,
    SessionMode, Stuck, ToolCall, ToolKind, TurnUsage,
};
use crate::protocol::agents::{
    ProjectAgentConfig, ProjectConfigReview, SessionId, SetupState, WrittenSoFar,
};
use crate::protocol::permissions::{
    PermissionAnswer, PermissionId, PermissionsEvent, PermissionsResponse,
};
use crate::protocol::projects::{Project, ProjectsEvent, ProjectsResponse};
use crate::protocol::terminals::{TerminalsEvent, TerminalsResponse};
use crate::protocol::{ErrorCode, Event, ProtocolError, Request, Response};

fn core_with(agent: ScriptedAgent) -> Core {
    Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .terminals(Arc::new(EchoTerminals::default()))
        .agents(Arc::new(agent))
        .build()
}

async fn call(core: &Core, json: serde_json::Value) -> Result<Response, ProtocolError> {
    let request: Request =
        serde_json::from_value(json).unwrap_or_else(|e| panic!("bad request: {e}"));
    core.handle(request).await
}

async fn ok(core: &Core, json: serde_json::Value) -> Response {
    call(core, json)
        .await
        .unwrap_or_else(|e| panic!("request failed: {e}"))
}

async fn code(core: &Core, json: serde_json::Value) -> ErrorCode {
    match call(core, json).await {
        Err(e) => e.code,
        Ok(r) => panic!("expected an error, got {r:?}"),
    }
}

async fn project(core: &Core) {
    ok(
        core,
        json!({"method": "projects.add", "params": {"root": crate::test_path!("/work/a")}}),
    )
    .await;
}

fn start(prompt: &str) -> serde_json::Value {
    json!({"method": "agents.start", "params": {
        "project": "p1", "agent": "claude", "mode": "direct", "prompt": prompt}})
}

/// Reads events until a session reaches `want`, returning every status seen.
async fn until(rx: &mut broadcast::Receiver<Event>, want: AgentStatus) -> Vec<AgentStatus> {
    let mut seen = Vec::new();
    loop {
        match Core::next_event(rx).await {
            Some(Event::Agents(AgentsEvent::Status { status, .. })) => {
                let done = status == want;
                seen.push(status);
                if done {
                    return seen;
                }
            }
            Some(_) => {}
            None => panic!("core closed while waiting for {want:?}"),
        }
    }
}

async fn transcript(core: &Core) -> Vec<AgentMessage> {
    match ok(
        core,
        json!({"method": "agents.transcript", "params": {"session": "s1"}}),
    )
    .await
    {
        Response::Agents(AgentsResponse::Transcript(t)) => {
            // Every text says when Ovra got it; tests compare the rest.
            for m in &t.messages {
                if let AgentMessage::UserText { at_ms, .. }
                | AgentMessage::AssistantText { at_ms, .. } = m
                {
                    assert!(at_ms.is_some(), "no time on {m:?}");
                }
            }
            t.messages.into_iter().map(super::untimed).collect()
        }
        other => panic!("unexpected {other:?}"),
    }
}

async fn pending_id(core: &Core) -> String {
    match ok(core, json!({"method": "permissions.pending"})).await {
        Response::Permissions(PermissionsResponse::Pending(p)) if p.len() == 1 => p[0].id.0.clone(),
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn a_session_streams_asks_and_waits_for_the_answer() {
    let core = core_with(ScriptedAgent::new(vec![vec![
        Step::Say("Looking."),
        Step::Use {
            tool: "Bash",
            input: json!({"command": "ls"}),
        },
    ]]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("List the files\nthen stop")).await;

    let seen = until(&mut rx, AgentStatus::WaitingForApproval).await;
    assert_eq!(
        seen,
        [
            AgentStatus::Starting,
            AgentStatus::Working,
            AgentStatus::WaitingForApproval
        ]
    );
    // The request says where it comes from and which folder paths are judged against.
    match ok(&core, json!({"method": "permissions.pending"})).await {
        Response::Permissions(PermissionsResponse::Pending(p)) => {
            assert_eq!(p[0].project.0, "p1");
            assert_eq!(p[0].cwd.as_deref(), Some(crate::test_path!("/work/a")));
        }
        other => panic!("unexpected {other:?}"),
    }
    let id = pending_id(&core).await;
    ok(
        &core,
        json!({"method": "permissions.answer", "params": {"id": id, "decision": "allow"}}),
    )
    .await;
    assert_eq!(
        until(&mut rx, AgentStatus::Idle).await,
        [AgentStatus::Working, AgentStatus::Idle]
    );

    insta::assert_json_snapshot!(transcript(&core).await);
    match ok(
        &core,
        json!({"method": "agents.list", "params": {"project": "p1"}}),
    )
    .await
    {
        Response::Agents(AgentsResponse::List(list)) => {
            assert_eq!(list[0].title, "List the files");
            assert_eq!(list[0].status, AgentStatus::Idle);
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn a_denied_tool_reports_the_reason_to_the_agent() {
    let core = core_with(ScriptedAgent::new(vec![vec![Step::Use {
        tool: "Edit",
        input: json!({"file_path": "a.rs"}),
    }]]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("edit")).await;
    until(&mut rx, AgentStatus::WaitingForApproval).await;
    let id = pending_id(&core).await;
    ok(
        &core,
        json!({"method": "permissions.answer",
        "params": {"id": id, "decision": "deny", "message": "not this file"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Idle).await;
    let result = transcript(&core).await.into_iter().find_map(|m| match m {
        AgentMessage::ToolResult {
            output, is_error, ..
        } => Some((output, is_error)),
        _ => None,
    });
    assert_eq!(result, Some(("not this file".to_owned(), true)));
    let again = json!({"method": "permissions.answer", "params": {"id": id, "decision": "allow"}});
    assert_eq!(code(&core, again).await, ErrorCode::NotFound);
}

#[tokio::test]
async fn a_scripted_agent_that_runs_hooks_is_refused_by_the_policy_without_asking() {
    let agent = ScriptedAgent::new(vec![vec![Step::Use {
        tool: "WebFetch",
        input: json!({"url": "x"}),
    }]])
    .runs_hooks();
    let core = core_with(agent);
    project(&core).await;
    ok(
        &core,
        json!({"method": "policy.set", "params": {"project": "p1", "policy": {"rules": [
            {"tool": "WebFetch", "action": "deny"}]}}}),
    )
    .await;
    let mut rx = core.subscribe();
    ok(&core, start("fetch")).await;
    let seen = until(&mut rx, AgentStatus::Idle).await;
    assert!(!seen.contains(&AgentStatus::WaitingForApproval));
    let result = transcript(&core).await.into_iter().find_map(|m| match m {
        AgentMessage::ToolResult { is_error, .. } => Some(is_error),
        _ => None,
    });
    assert_eq!(result, Some(true));
}

#[tokio::test]
async fn each_message_plays_the_next_turn_until_stopped() {
    let core = core_with(ScriptedAgent::new(vec![
        vec![Step::Say("one")],
        vec![Step::Say("two")],
    ]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;
    ok(
        &core,
        json!({"method": "agents.send", "params": {"session": "s1", "text": "more"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Idle).await;
    ok(
        &core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Stopped).await;

    let said: Vec<String> = transcript(&core)
        .await
        .into_iter()
        .filter_map(|m| match m {
            AgentMessage::UserText { text, .. } | AgentMessage::AssistantText { text, .. } => {
                Some(text)
            }
            _ => None,
        })
        .collect();
    assert_eq!(said, ["go", "one", "more", "two"]);
    let send = json!({"method": "agents.send", "params": {"session": "s1", "text": "late"}});
    assert_eq!(code(&core, send).await, ErrorCode::Conflict);
}

#[tokio::test]
async fn one_direct_session_per_project() {
    let core = core_with(ScriptedAgent::new(vec![vec![Step::Fail("no model")]]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("first")).await;
    assert_eq!(code(&core, start("second")).await, ErrorCode::Conflict);
    until(
        &mut rx,
        AgentStatus::Failed {
            message: "no model".into(),
        },
    )
    .await;
    // The failed session no longer holds the main checkout.
    ok(&core, start("third")).await;

    let isolated = json!({"method": "agents.start", "params": {
        "project": "p1", "agent": "claude", "mode": "isolated", "prompt": "x"}});
    assert_eq!(code(&core, isolated).await, ErrorCode::Unavailable);
    let unknown = json!({"method": "agents.start", "params": {
        "project": "nope", "agent": "claude", "mode": "direct", "prompt": "x"}});
    assert_eq!(code(&core, unknown).await, ErrorCode::NotFound);
}

#[tokio::test]
async fn a_finished_direct_session_gives_the_folder_to_the_next() {
    let core = core_with(ScriptedAgent::new(vec![vec![Step::Say("done")]]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("first")).await;
    until(&mut rx, AgentStatus::Idle).await;
    // Idle with nothing of its agent's waiting: the next one starts, and
    // the first stops (`agents.resume` continues it).
    ok(&core, start("second")).await;
    until(&mut rx, AgentStatus::Stopped).await;
    let list = sessions(&core).await;
    let first = list.iter().find(|s| s.title == "first");
    let first = first.unwrap_or_else(|| panic!("no first session"));
    assert_eq!(first.status, AgentStatus::Stopped);
    // Its turn had finished: it reads as finished, not as one the person stopped.
    assert!(first.idle_at_quit);
    assert!(
        list.iter()
            .any(|s| s.title == "second" && !s.status.is_ended())
    );
}

#[tokio::test]
async fn an_ended_session_drops_its_permission_requests() {
    let core = core_with(ScriptedAgent::default());
    project(&core).await;
    ok(&core, start("x")).await;
    let host = host(&core);
    let mut rx = core.subscribe();
    let asking = tokio::spawn({
        let host = host.clone();
        async move {
            host.ask(crate::fakes::tool("Bash", json!({})), None, None)
                .await
        }
    });
    until(&mut rx, AgentStatus::WaitingForApproval).await;
    host.status(AgentStatus::Stopped);
    let answer = asking.await.unwrap_or_else(|e| panic!("ask panicked: {e}"));
    assert_eq!(answer.message.as_deref(), Some("the session ended"));
    let mut resolved = false;
    while let Ok(event) = rx.try_recv() {
        resolved |= matches!(event, Event::Permissions(PermissionsEvent::Resolved { .. }));
    }
    assert!(resolved, "the dropped request was not resolved");
}

#[tokio::test]
async fn a_request_put_back_is_announced_again_or_denied_once_its_session_ended() {
    let core = core_with(ScriptedAgent::default());
    project(&core).await;
    ok(&core, start("x")).await;
    let host = host(&core);
    let mut rx = core.subscribe();
    let asking = tokio::spawn({
        let host = host.clone();
        async move {
            host.ask(crate::fakes::tool("Bash", json!({})), None, None)
                .await
        }
    });
    until(&mut rx, AgentStatus::WaitingForApproval).await;
    let sessions = core.inner_sessions();
    let id = PermissionId(pending_id(&core).await);
    let take = || {
        sessions
            .permissions
            .take(&id)
            .unwrap_or_else(|| panic!("{id:?} is not pending"))
    };
    let events = |rx: &mut broadcast::Receiver<Event>| {
        let mut seen = Vec::new();
        while let Ok(event) = rx.try_recv() {
            match event {
                Event::Permissions(PermissionsEvent::Requested(r)) => {
                    seen.push(("requested", r.id))
                }
                Event::Permissions(PermissionsEvent::Resolved { id, .. }) => {
                    seen.push(("resolved", id));
                }
                _ => {}
            }
        }
        seen
    };

    // Taken, as "Always allow" does, and put back: pending and announced again.
    sessions.put_back(take(), &core.sink());
    assert_eq!(pending_id(&core).await, id.0);
    assert_eq!(events(&mut rx), [("requested", id.clone())]);

    // The session ends while the request is taken: its end cannot deny it,
    // so putting it back does.
    let taken = take();
    host.status(AgentStatus::Stopped);
    sessions.put_back(taken, &core.sink());
    let answer = asking.await.unwrap_or_else(|e| panic!("ask panicked: {e}"));
    assert_eq!(answer.message.as_deref(), Some("the session ended"));
    match ok(&core, json!({"method": "permissions.pending"})).await {
        Response::Permissions(PermissionsResponse::Pending(p)) => assert!(p.is_empty()),
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(events(&mut rx), [("resolved", id)]);
}

/// A host for session s1 of p1, to report as a runtime would.
fn host(core: &Core) -> crate::agents::AgentHost {
    crate::agents::AgentHost::new(
        crate::protocol::agents::SessionId("s1".into()),
        crate::protocol::projects::ProjectId("p1".into()),
        core.inner_sessions(),
        core.sink(),
    )
}

async fn sessions(core: &Core) -> Vec<SessionInfo> {
    match ok(
        core,
        json!({"method": "agents.list", "params": {"project": "p1"}}),
    )
    .await
    {
        Response::Agents(AgentsResponse::List(list)) => list,
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn stopping_a_waiting_session_denies_its_request() {
    let core = core_with(ScriptedAgent::new(vec![vec![
        Step::Use {
            tool: "Bash",
            input: json!({"command": "rm -rf build"}),
        },
        Step::Use {
            tool: "Bash",
            input: json!({"command": "make"}),
        },
    ]]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("clean")).await;
    until(&mut rx, AgentStatus::WaitingForApproval).await;
    let id = pending_id(&core).await;
    let stop = json!({"method": "agents.stop", "params": {"session": "s1"}});
    ok(&core, stop.clone()).await;
    let send = json!({"method": "agents.send", "params": {"session": "s1", "text": "more"}});
    assert_eq!(code(&core, send).await, ErrorCode::Conflict);
    until(&mut rx, AgentStatus::Stopped).await;

    let results: Vec<(String, bool)> = transcript(&core)
        .await
        .into_iter()
        .filter_map(|m| match m {
            AgentMessage::ToolResult {
                output, is_error, ..
            } => Some((output, is_error)),
            _ => None,
        })
        .collect();
    // The second tool was denied without asking anyone.
    let stopped = ("the session was stopped".to_owned(), true);
    assert_eq!(results, [stopped.clone(), stopped]);
    match ok(&core, json!({"method": "permissions.pending"})).await {
        Response::Permissions(PermissionsResponse::Pending(p)) => assert!(p.is_empty()),
        other => panic!("unexpected {other:?}"),
    }
    let answer = json!({"method": "permissions.answer", "params": {"id": id, "decision": "allow"}});
    assert_eq!(code(&core, answer).await, ErrorCode::NotFound);
    // Stopping again does nothing.
    ok(&core, stop).await;
}

#[tokio::test]
async fn an_interrupt_ends_the_turn_and_denies_the_waiting_tool() {
    let core = core_with(ScriptedAgent::new(vec![
        vec![
            Step::Use {
                tool: "Bash",
                input: json!({"command": "make"}),
            },
            Step::Say("built"),
        ],
        vec![Step::Say("next")],
    ]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("build")).await;
    until(&mut rx, AgentStatus::WaitingForApproval).await;
    let interrupt = json!({"method": "agents.interrupt", "params": {"session": "s1"}});
    ok(&core, interrupt.clone()).await;
    until(&mut rx, AgentStatus::Idle).await;
    assert!(
        sessions(&core).await[0].turn_stopped,
        "the person stopped it"
    );
    // The session goes on with the next message.
    ok(
        &core,
        json!({"method": "agents.send", "params": {"session": "s1", "text": "go on"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Idle).await;

    let texts: Vec<String> = transcript(&core)
        .await
        .into_iter()
        .filter_map(|m| match m {
            AgentMessage::AssistantText { text, .. } => Some(text),
            AgentMessage::ToolResult { output, .. } => Some(output),
            _ => None,
        })
        .collect();
    assert_eq!(texts, ["the turn was interrupted", "next"]);
    assert!(
        !sessions(&core).await[0].turn_stopped,
        "a new message clears it"
    );
    ok(
        &core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Stopped).await;
    assert_eq!(code(&core, interrupt).await, ErrorCode::Conflict);
}

#[tokio::test]
async fn the_state_machine_ignores_reports_that_make_no_sense() {
    let core = core_with(ScriptedAgent::default());
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("x")).await;
    until(&mut rx, AgentStatus::Idle).await;
    let host = host(&core);
    let asking = tokio::spawn({
        let host = host.clone();
        async move {
            host.ask(crate::fakes::tool("Bash", json!({})), None, None)
                .await
        }
    });
    until(&mut rx, AgentStatus::WaitingForApproval).await;
    // A request still waits: neither working nor idle shows.
    host.status(AgentStatus::Working);
    host.status(AgentStatus::Idle);
    assert_eq!(
        sessions(&core).await[0].status,
        AgentStatus::WaitingForApproval
    );
    let id = pending_id(&core).await;
    ok(
        &core,
        json!({"method": "permissions.answer", "params": {"id": id, "decision": "allow"}}),
    )
    .await;
    let answer = asking.await.unwrap_or_else(|e| panic!("ask panicked: {e}"));
    assert_eq!(answer, PermissionAnswer::allow());
    assert_eq!(sessions(&core).await[0].status, AgentStatus::Working);

    host.status(AgentStatus::Failed {
        message: "crashed".into(),
    });
    host.status(AgentStatus::Idle);
    host.status(AgentStatus::Stopped);
    let late = host
        .ask(crate::fakes::tool("Bash", json!({})), None, None)
        .await;
    assert_eq!(late.message.as_deref(), Some("the session ended"));

    let mut seen = Vec::new();
    while let Ok(event) = rx.try_recv() {
        match event {
            Event::Agents(AgentsEvent::Status { status, .. }) => seen.push(status),
            Event::Permissions(PermissionsEvent::Requested(r)) => panic!("asked again: {r:?}"),
            _ => {}
        }
    }
    let failed = AgentStatus::Failed {
        message: "crashed".into(),
    };
    assert_eq!(seen, [AgentStatus::Working, failed.clone()]);
    assert_eq!(sessions(&core).await[0].status, failed);
}

#[tokio::test]
async fn a_request_the_agent_cancels_is_withdrawn() {
    let core = core_with(ScriptedAgent::default());
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("x")).await;
    until(&mut rx, AgentStatus::Idle).await;
    let host = host(&core);
    let asking = tokio::spawn({
        let host = host.clone();
        async move {
            host.ask(crate::fakes::tool("Bash", json!({})), None, None)
                .await
        }
    });
    until(&mut rx, AgentStatus::WaitingForApproval).await;
    asking.abort();
    let mut resolved = false;
    loop {
        match Core::next_event(&mut rx).await {
            Some(Event::Permissions(PermissionsEvent::Resolved { .. })) => resolved = true,
            Some(Event::Agents(AgentsEvent::Status { status, .. })) => {
                assert_eq!(status, AgentStatus::Working);
                break;
            }
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
    assert!(resolved, "the withdrawn request was not resolved");
    match ok(&core, json!({"method": "permissions.pending"})).await {
        Response::Permissions(PermissionsResponse::Pending(p)) => assert!(p.is_empty()),
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn sessions_add_up_their_usage() {
    let core = core_with(ScriptedAgent::default());
    project(&core).await;
    ok(&core, start("x")).await;
    let host = host(&core);
    for cost in [Some(1_500), None] {
        host.message(AgentMessage::TurnEnd {
            usage: TurnUsage {
                input_tokens: 100,
                output_tokens: 20,
                cost_micro_usd: cost,
                ..TurnUsage::default()
            },
            point: None,
        });
    }
    insta::assert_json_snapshot!(sessions(&core).await[0].usage, @r#"
    {
      "input_tokens": 200,
      "output_tokens": 40,
      "cost_micro_usd": 1500
    }
    "#);
}

#[tokio::test]
async fn prompts_must_say_something_and_fit() {
    let core = core_with(ScriptedAgent::default());
    project(&core).await;
    assert_eq!(code(&core, start(" \n ")).await, ErrorCode::BadRequest);
    let long = "a".repeat(64 * 1024 + 1);
    assert_eq!(code(&core, start(&long)).await, ErrorCode::BadRequest);
    ok(&core, start("ok")).await;
    let empty = json!({"method": "agents.send", "params": {"session": "s1", "text": ""}});
    assert_eq!(code(&core, empty).await, ErrorCode::BadRequest);
}

#[tokio::test]
async fn removing_a_project_stops_its_sessions() {
    let core = core_with(ScriptedAgent::default());
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("x")).await;
    until(&mut rx, AgentStatus::Idle).await;
    ok(
        &core,
        json!({"method": "projects.remove", "params": {"id": "p1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Stopped).await;
}

#[tokio::test]
async fn old_ended_sessions_are_forgotten() {
    // Without a runtime every start fails, so each session ends at once.
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .build();
    project(&core).await;
    for _ in 0..55 {
        assert_eq!(code(&core, start("x")).await, ErrorCode::Unavailable);
    }
    let ids: Vec<String> = sessions(&core).await.into_iter().map(|s| s.id.0).collect();
    // Fifty kept when the last one started, plus the last one.
    let kept: Vec<String> = (5..=55).map(|n| format!("s{n}")).collect();
    assert_eq!(ids, kept);
}

/// `agents.history` for `query` (and `project`), as `id: snippet` lines.
async fn history(core: &Core, query: &str, project: Option<&str>) -> Vec<String> {
    let request =
        json!({"method": "agents.history", "params": {"query": query, "project": project}});
    match ok(core, request).await {
        Response::Agents(AgentsResponse::History(found)) => found
            .into_iter()
            .map(|e| match e.snippet {
                Some(s) => format!("{}: {}", e.session.id.0, s.text),
                None => e.session.id.0,
            })
            .collect(),
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn history_finds_sessions_of_every_project_by_what_they_said() {
    let core = core_with(ScriptedAgent::new(vec![vec![Step::Say(
        "Looked around.\nFixed the login bug in auth.rs",
    )]]));
    project(&core).await;
    ok(
        &core,
        json!({"method": "projects.add", "params": {"root": crate::test_path!("/work/b")}}),
    )
    .await;
    let mut rx = core.subscribe();
    ok(&core, start("Fix login")).await;
    until(&mut rx, AgentStatus::Idle).await;
    let second = json!({"method": "agents.start", "params": {
        "project": "p2", "agent": "claude", "mode": "direct", "prompt": "Write the README"}});
    ok(&core, second).await;
    until(&mut rx, AgentStatus::Idle).await;

    let found = [
        ("", None),
        ("LOGIN", None),
        ("readme AUTH", None),
        ("auth", Some("p1")),
        ("login nothing", None),
    ];
    let mut lines = Vec::new();
    for (query, project) in found {
        let ids = history(&core, query, project).await;
        lines.push(format!("{query:?} in {project:?}: {ids:?}"));
    }
    insta::assert_snapshot!(lines.join("\n"), @r#"
    "" in None: ["s2", "s1"]
    "LOGIN" in None: ["s2: Fixed the login bug in auth.rs", "s1"]
    "readme AUTH" in None: ["s2: Fixed the login bug in auth.rs"]
    "auth" in Some("p1"): ["s1: Fixed the login bug in auth.rs"]
    "login nothing" in None: []
    "#);
    let info = &sessions(&core).await[0];
    assert!(info.started_ms.is_some() && info.active_ms >= info.started_ms);
}

#[tokio::test]
async fn terminals_open_in_the_project_root() {
    let core = core_with(ScriptedAgent::default());
    project(&core).await;
    let mut rx = core.subscribe();
    let opened = ok(
        &core,
        json!({"method": "terminals.open",
        "params": {"project": "p1", "size": {"cols": 80, "rows": 24}}}),
    )
    .await;
    insta::assert_json_snapshot!(opened, @r#"
    {
      "type": "terminals.opened",
      "data": {
        "id": "t1"
      }
    }
    "#);
    ok(
        &core,
        json!({"method": "terminals.input", "params": {"id": "t1", "data": "ls\r"}}),
    )
    .await;
    let scrollback = ok(
        &core,
        json!({"method": "terminals.scrollback", "params": {"id": "t1"}}),
    )
    .await;
    assert_eq!(
        scrollback,
        Response::Terminals(TerminalsResponse::Scrollback {
            data: "ls\r".into(),
            seq: 1
        })
    );
    ok(
        &core,
        json!({"method": "terminals.close", "params": {"id": "t1"}}),
    )
    .await;
    let mut events = Vec::new();
    while let Ok(Event::Terminals(e)) = rx.try_recv() {
        events.push(e);
    }
    assert!(
        matches!(&events[..], [TerminalsEvent::Output { data, seq: 1, .. }, TerminalsEvent::Exited { .. }] if data == "ls\r")
    );
    let input = json!({"method": "terminals.input", "params": {"id": "t1", "data": "x"}});
    assert_eq!(code(&core, input).await, ErrorCode::NotFound);
}

#[tokio::test]
async fn terminals_open_in_a_folder_of_the_project_only() {
    let (fs, terminals) = (
        Arc::new(MemoryFs::default()),
        Arc::new(EchoTerminals::default()),
    );
    let root = std::path::Path::new(crate::test_path!("/work/a"));
    fs.put(root, "src/ui/app.ts", "");
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(fs)
        .terminals(terminals.clone())
        .build();
    project(&core).await;
    let open = |cwd: &str| {
        json!({"method": "terminals.open",
        "params": {"project": "p1", "size": {"cols": 80, "rows": 24}, "cwd": cwd}})
    };
    ok(&core, open("src/ui")).await;
    ok(&core, open("")).await;
    assert_eq!(
        code(&core, open("src/ui/app.ts")).await,
        ErrorCode::NotFound
    );
    assert_eq!(code(&core, open("missing")).await, ErrorCode::NotFound);
    assert_eq!(code(&core, open("../b")).await, ErrorCode::Forbidden);
    let cwds: Vec<_> = terminals
        .open_terminals()
        .into_iter()
        .map(|(_, cwd, _)| cwd)
        .collect();
    assert_eq!(cwds, [root.join("src").join("ui"), root.to_path_buf()]);
}

#[tokio::test]
async fn terminals_open_in_a_tasks_work_dir_for_its_commands() {
    // "Continue in Terminal" from a `!` command: the shell starts where the
    // task's commands run.
    let terminals = Arc::new(EchoTerminals::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(Arc::new(MemoryFs::default()))
        .agents(Arc::new(ScriptedAgent::new(vec![vec![Step::Say("on it")]])))
        .terminals(terminals.clone())
        .build();
    project(&core).await;
    ok(
        &core,
        json!({"method": "agents.start", "params": {
            "project": "p1", "agent": "claude", "mode": "direct", "prompt": "look"}}),
    )
    .await;
    let open = |session: &str| {
        json!({"method": "terminals.open",
        "params": {"project": "p1", "size": {"cols": 80, "rows": 24}, "cwd": "src", "session": session}})
    };
    ok(&core, open("s1")).await;
    assert_eq!(code(&core, open("s9")).await, ErrorCode::NotFound);
    let cwds: Vec<_> = terminals
        .open_terminals()
        .into_iter()
        .map(|(_, cwd, _)| cwd)
        .collect();
    // A task in the project's folder: its root, whatever `cwd` says.
    assert_eq!(
        cwds,
        [std::path::PathBuf::from(crate::test_path!("/work/a"))]
    );
}

#[tokio::test]
async fn setup_checks_the_saved_path_and_only_absolute_paths_are_saved() {
    let core = core_with(ScriptedAgent::default());
    let setup = |core: &Core| {
        let core = core.clone();
        async move {
            match ok(
                &core,
                json!({"method": "agents.setup", "params": {"agent": "claude"}}),
            )
            .await
            {
                Response::Agents(AgentsResponse::Setup(setup)) => setup,
                other => panic!("unexpected {other:?}"),
            }
        }
    };
    assert_eq!(setup(&core).await.path, None);
    let set = |path: serde_json::Value| json!({"method": "agents.set_path", "params": {"agent": "claude", "path": path}});
    assert_eq!(
        code(&core, set(json!("bin/claude"))).await,
        ErrorCode::BadRequest
    );
    ok(&core, set(json!(crate::test_path!("/opt/claude")))).await;
    let saved = setup(&core).await;
    assert_eq!(
        saved.path.as_deref(),
        Some(crate::test_path!("/opt/claude"))
    );
    assert_eq!(saved.state, SetupState::Ready);
    // An empty field clears the path.
    ok(&core, set(json!("  "))).await;
    assert_eq!(setup(&core).await.path, None);
}

fn config(fingerprint: &str) -> ProjectAgentConfig {
    ProjectAgentConfig {
        fingerprint: fingerprint.into(),
        items: Vec::new(),
    }
}

fn trust(fingerprint: Option<&str>) -> serde_json::Value {
    json!({"method": "projects.trust", "params": {
        "id": "p1", "trusted": fingerprint.is_some(), "fingerprint": fingerprint}})
}

async fn review(core: &Core) -> ProjectConfigReview {
    match ok(
        core,
        json!({"method": "agents.project_config", "params": {"project": "p1"}}),
    )
    .await
    {
        Response::Agents(AgentsResponse::ProjectConfig(review)) => review,
        other => panic!("unexpected {other:?}"),
    }
}

/// Starts a session, waits until it is idle, stops it and returns whether
/// it was started as trusted.
async fn run_once(core: &Core, agent: &ScriptedAgent, rx: &mut broadcast::Receiver<Event>) -> bool {
    ok(core, start("go")).await;
    until(rx, AgentStatus::Idle).await;
    let id = format!(
        "s{}",
        agent.started.lock().map(|s| s.len()).unwrap_or_default()
    );
    ok(
        core,
        json!({"method": "agents.stop", "params": {"session": id}}),
    )
    .await;
    until(rx, AgentStatus::Stopped).await;
    let started = agent.started.lock().map(|s| s.clone()).unwrap_or_default();
    started.last().is_some_and(|s| s.trusted)
}

#[tokio::test]
async fn sessions_get_the_chosen_executable_and_the_project_trust() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![]]));
    *agent
        .config
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = config("a");
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    ok(
        &core,
        json!({"method": "agents.set_path", "params": {"agent": "claude", "path": crate::test_path!("/opt/claude")}}),
    )
    .await;
    assert!(!run_once(&core, &agent, &mut rx).await);
    assert_eq!(review(&core).await.trusted, None);

    // Trusting needs what was reviewed, and only that.
    assert_eq!(
        code(
            &core,
            json!({"method": "projects.trust", "params": {"id": "p1", "trusted": true}})
        )
        .await,
        ErrorCode::BadRequest
    );
    assert_eq!(code(&core, trust(Some("old"))).await, ErrorCode::Conflict);
    let trusted = ok(&core, trust(Some("a"))).await;
    assert!(matches!(
        trusted,
        Response::Projects(ProjectsResponse::Project(Project { trusted: true, .. }))
    ));
    assert!(matches!(
        Core::next_event(&mut rx).await,
        Some(Event::Projects(ProjectsEvent::Changed { .. }))
    ));
    assert!(review(&core).await.applies());
    assert!(run_once(&core, &agent, &mut rx).await);

    // Changed settings (a git pull) do not load until trusted again.
    *agent
        .config
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = config("b");
    let changed = review(&core).await;
    assert!(!changed.applies());
    assert_eq!(changed.trusted, Some(config("a")));
    assert!(!run_once(&core, &agent, &mut rx).await);
    ok(&core, trust(Some("b"))).await;
    assert!(run_once(&core, &agent, &mut rx).await);

    ok(&core, trust(None)).await;
    assert!(!run_once(&core, &agent, &mut rx).await);
    let started = agent.started.lock().map(|s| s.clone()).unwrap_or_default();
    let opt = Some(std::path::PathBuf::from(crate::test_path!("/opt/claude")));
    assert!(started.iter().all(|s| s.executable == opt));
    assert_eq!(
        code(
            &core,
            json!({"method": "projects.trust", "params": {"id": "p9", "trusted": false}})
        )
        .await,
        ErrorCode::NotFound
    );
}

/// Two cores over the same projects and sessions: a run, then a restart.
fn restartable(
    agent: ScriptedAgent,
    projects: &Arc<MemoryProjects>,
    kept: &Arc<MemorySessions>,
) -> Core {
    Core::builder("test")
        .projects(projects.clone())
        .sessions(kept.clone())
        .agents(Arc::new(agent))
        .build()
}

#[tokio::test]
async fn sessions_survive_a_restart_and_resume() {
    let projects = Arc::new(MemoryProjects::default());
    let kept = Arc::new(MemorySessions::default());
    let first = restartable(
        ScriptedAgent::new(vec![vec![Step::Say("one")]]),
        &projects,
        &kept,
    );
    project(&first).await;
    let mut rx = first.subscribe();
    ok(&first, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;
    host(&first).message(AgentMessage::TurnEnd {
        usage: TurnUsage {
            input_tokens: 7,
            output_tokens: 3,
            cost_micro_usd: Some(40),
            ..TurnUsage::default()
        },
        point: None,
    });
    // A status change saves the summed usage, as after every real turn.
    host(&first).status(AgentStatus::Working);
    assert!(
        !sessions(&first).await[0].resumable,
        "a running session is not resumable"
    );
    drop(first);

    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("two")]]));
    let second = Core::builder("test")
        .projects(projects)
        .sessions(kept)
        .agents(agent.clone())
        .build();
    // It ran when the core quit, so it shows as stopped and can resume.
    let before = sessions(&second).await;
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].status, AgentStatus::Stopped);
    assert!(before[0].resumable);
    assert!(before[0].interrupted && !before[0].idle_at_quit);
    assert_eq!(before[0].usage.cost_micro_usd, Some(40));
    let said = |t: Vec<AgentMessage>| -> Vec<String> {
        t.into_iter()
            .filter_map(|m| match m {
                AgentMessage::UserText { text, .. } | AgentMessage::AssistantText { text, .. } => {
                    Some(text)
                }
                _ => None,
            })
            .collect()
    };
    assert_eq!(said(transcript(&second).await), ["go", "one"]);

    let mut rx = second.subscribe();
    let resume = json!({"method": "agents.resume", "params": {"session": "s1", "prompt": "again"}});
    ok(&second, resume.clone()).await;
    until(&mut rx, AgentStatus::Idle).await;
    assert_eq!(
        said(transcript(&second).await),
        ["go", "one", "again", "two"]
    );
    let resumed = agent.started.lock().unwrap_or_else(|e| e.into_inner())[0]
        .resume
        .clone();
    assert_eq!(resumed.as_deref(), Some("scripted-s1"));
    // Running again: neither a second resume nor a new direct session.
    assert_eq!(code(&second, resume).await, ErrorCode::Conflict);
    ok(
        &second,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Stopped).await;
    // New sessions do not reuse kept ids.
    match ok(&second, start("new")).await {
        Response::Agents(AgentsResponse::Session(info)) => assert_eq!(info.id.0, "s2"),
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn a_finished_turn_reads_as_finished_after_a_restart() {
    let projects = Arc::new(MemoryProjects::default());
    let kept = Arc::new(MemorySessions::default());
    let first = restartable(
        ScriptedAgent::new(vec![vec![Step::Say("one")]]),
        &projects,
        &kept,
    );
    project(&first).await;
    let mut rx = first.subscribe();
    ok(&first, start("done")).await;
    until(&mut rx, AgentStatus::Idle).await;
    drop(first);

    let second = restartable(
        ScriptedAgent::new(vec![vec![Step::Say("two")]]),
        &projects,
        &kept,
    );
    let done = sessions(&second).await.remove(0);
    assert_eq!(done.status, AgentStatus::Stopped);
    assert!(done.idle_at_quit && !done.interrupted, "{done:?}");

    // Once it runs again, it no longer reads as finished.
    let mut rx = second.subscribe();
    let resume = json!({"method": "agents.resume", "params": {"session": "s1", "prompt": "again"}});
    ok(&second, resume).await;
    until(&mut rx, AgentStatus::Idle).await;
    assert!(!sessions(&second).await[0].idle_at_quit);
}

#[tokio::test]
async fn tool_calls_saved_before_calls_had_terms_get_them_when_loaded() {
    let projects = Arc::new(MemoryProjects::default());
    let kept = Arc::new(MemorySessions::default());
    let first = restartable(ScriptedAgent::new(vec![vec![]]), &projects, &kept);
    project(&first).await;
    let mut rx = first.subscribe();
    ok(&first, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;
    // A transcript line written before `call` existed.
    let old: AgentMessage = serde_json::from_value(
        json!({"kind": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "ls"}}),
    )
    .unwrap_or_else(|e| panic!("bad message: {e}"));
    host(&first).message(old);
    host(&first).status(AgentStatus::Idle);
    drop(first);

    let second = restartable(ScriptedAgent::new(vec![]), &projects, &kept);
    let calls: Vec<_> = transcript(&second)
        .await
        .into_iter()
        .filter_map(|m| match m {
            AgentMessage::ToolUse { call, .. } => Some(call),
            _ => None,
        })
        .collect();
    assert_eq!(
        calls,
        [ToolCall {
            kind: ToolKind::Execute,
            command: Some("ls".into()),
            ..ToolCall::default()
        }]
    );
}

#[tokio::test]
async fn a_session_without_the_agents_id_cannot_resume() {
    let projects = Arc::new(MemoryProjects::default());
    let kept = Arc::new(MemorySessions::default());
    // Without a runtime the start fails before any agent reports an id.
    let core = Core::builder("test")
        .projects(projects.clone())
        .sessions(kept.clone())
        .build();
    project(&core).await;
    assert_eq!(code(&core, start("x")).await, ErrorCode::Unavailable);
    assert!(!sessions(&core).await[0].resumable);
    let resume = json!({"method": "agents.resume", "params": {"session": "s1", "prompt": "again"}});
    assert_eq!(code(&core, resume).await, ErrorCode::Conflict);
    let unknown =
        json!({"method": "agents.resume", "params": {"session": "s9", "prompt": "again"}});
    assert_eq!(code(&core, unknown).await, ErrorCode::NotFound);
}

/// Answers every request with who called and what.
#[derive(Debug)]
struct WhoTools;

impl crate::services::IdeTools for WhoTools {
    fn handle(
        &self,
        core: Core,
        caller: crate::services::ToolCaller,
        message: serde_json::Value,
    ) -> crate::services::BoxFuture<'_, Option<serde_json::Value>> {
        Box::pin(async move {
            let id = message.get("id")?.clone();
            let mode = match core
                .handle(serde_json::from_value(json!({"method": "info.get"})).ok()?)
                .await
            {
                Ok(Response::Info(crate::protocol::info::InfoResponse::Info(info))) => info.mode,
                _ => String::new(),
            };
            Some(
                json!({"id": id, "session": caller.session.0, "role": format!("{:?}", caller.role), "mode": mode}),
            )
        })
    }
}

#[tokio::test]
async fn ide_tool_calls_reach_the_tools_with_the_caller() {
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .ide_tools(Arc::new(WhoTools))
        .build();
    let host = crate::agents::AgentHost::new(
        crate::protocol::agents::SessionId("s7".into()),
        crate::protocol::projects::ProjectId("p1".into()),
        core.inner_sessions(),
        core.sink(),
    );
    let role = crate::services::ToolRole::Worker;
    let reply = host
        .call_ide(
            role,
            json!({"jsonrpc": "2.0", "id": 3, "method": "tools/list"}),
        )
        .await;
    assert_eq!(
        reply,
        Some(json!({"id": 3, "session": "s7", "role": "Worker", "mode": "test"}))
    );
    let notification = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert_eq!(host.call_ide(role, notification).await, None);
    // Without wired tools, a request gets a JSON-RPC error instead of silence.
    let bare = Core::new("test");
    let host = crate::agents::AgentHost::new(
        crate::protocol::agents::SessionId("s1".into()),
        crate::protocol::projects::ProjectId("p1".into()),
        bare.inner_sessions(),
        bare.sink(),
    );
    let reply = host
        .call_ide(
            role,
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        )
        .await;
    assert_eq!(
        reply.and_then(|r| r["error"]["code"].as_i64()),
        Some(-32601)
    );
}

#[tokio::test]
async fn a_session_says_who_pays_once_the_agent_tells() {
    let core = core_with(ScriptedAgent::new(vec![vec![Step::Say("hi")]]));
    project(&core).await;
    ok(&core, start("x")).await;
    assert_eq!(sessions(&core).await[0].billing, None);
    let mut rx = core.subscribe();
    let cloud = crate::protocol::agents::Billing::Cloud {
        provider: "bedrock".into(),
    };
    host(&core).billing(cloud.clone());
    host(&core).billing(cloud.clone());
    assert_eq!(sessions(&core).await[0].billing, Some(cloud));
    let mut told = 0;
    while let Ok(event) = rx.try_recv() {
        told += usize::from(matches!(event, Event::Agents(AgentsEvent::Billing { .. })));
    }
    assert_eq!(told, 1, "the same answer again is no news");
}

#[tokio::test]
async fn a_session_says_how_it_is_sandboxed_once_the_runtime_tells() {
    use crate::protocol::agents::{SandboxNetwork, SandboxReport};
    let core = core_with(ScriptedAgent::new(vec![vec![Step::Say("hi")]]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("x")).await;
    let reported = |rx: &mut broadcast::Receiver<Event>| {
        let mut told = Vec::new();
        while let Ok(event) = rx.try_recv() {
            if let Event::Agents(AgentsEvent::Sandbox { sandbox, .. }) = event {
                told.push(sandbox);
            }
        }
        told
    };
    // The scripted agent reports "no sandbox" when it spawns.
    assert_eq!(reported(&mut rx), vec![None]);
    let info = &sessions(&core).await[0];
    assert!(info.sandbox_reported);
    assert_eq!(info.sandbox, None);

    let boxed = SandboxReport {
        name: "test".into(),
        network: SandboxNetwork::Proxy,
        gaps: Vec::new(),
    };
    host(&core).sandboxed(Some(boxed.clone()));
    host(&core).sandboxed(Some(boxed.clone()));
    assert_eq!(
        reported(&mut rx),
        vec![Some(boxed.clone())],
        "the same report again is no news"
    );
    assert_eq!(sessions(&core).await[0].sandbox, Some(boxed));
}

/// Notes, as each process spawns, whether the session still holds a
/// sandbox report from before.
#[derive(Debug)]
struct Watching {
    agent: ScriptedAgent,
    reported_at_spawn: std::sync::Mutex<Vec<bool>>,
}

impl crate::services::AgentRuntime for Watching {
    fn start(
        &self,
        spec: crate::services::AgentSpec,
        host: crate::agents::AgentHost,
    ) -> crate::services::Result<Box<dyn crate::services::RunningAgent>> {
        let reported = host
            .sessions
            .find(&host.session, |s| s.info().sandbox_reported)
            .unwrap_or(true);
        self.reported_at_spawn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(reported);
        self.agent.start(spec, host)
    }
}

#[tokio::test]
async fn a_resumed_session_reports_its_sandbox_anew() {
    use crate::protocol::agents::{SandboxNetwork, SandboxReport};
    let boxed = SandboxReport {
        name: "test".into(),
        network: SandboxNetwork::Proxy,
        gaps: Vec::new(),
    };
    let agent = ScriptedAgent::new(vec![vec![Step::Say("hi")]]);
    *agent
        .sandbox
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(boxed.clone());
    let watching = Arc::new(Watching {
        agent,
        reported_at_spawn: std::sync::Mutex::default(),
    });
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(watching.clone())
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    let mut events = core.subscribe();
    ok(&core, start("x")).await;
    until(&mut rx, AgentStatus::Idle).await;
    host(&core).status(AgentStatus::Stopped);
    ok(
        &core,
        json!({"method": "agents.resume", "params": {"session": "s1", "prompt": "again"}}),
    )
    .await;
    let mut told = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let Event::Agents(AgentsEvent::Sandbox { sandbox, .. }) = event {
            told.push(sandbox);
        }
    }
    // The same report, but from a new process: the front end cleared the
    // old one on `starting` and needs it again.
    assert_eq!(told, vec![Some(boxed.clone()), Some(boxed.clone())]);
    assert_eq!(
        *watching
            .reported_at_spawn
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
        vec![false, false],
        "between the restart and the new report, nothing is reported"
    );
    let info = &sessions(&core).await[0];
    assert!(info.sandbox_reported);
    assert_eq!(info.sandbox, Some(boxed));
}

#[tokio::test]
async fn a_command_that_would_wait_for_a_terminal_is_turned_back() {
    use crate::agents::BeforeTool;
    let core = core_with(ScriptedAgent::new(vec![vec![Step::Say("hi")]]));
    project(&core).await;
    ok(&core, start("x")).await;
    let host = host(&core);
    let bash = |command: &str| json!({"tool_use_id": "t1", "tool_name": "Bash", "tool_input": {"command": command}});
    assert!(matches!(
        crate::fakes::before_hook(&host, &bash("git commit")).await,
        BeforeTool::Deny(why) if why.contains("pass -m")
    ));
    assert_eq!(
        crate::fakes::before_hook(&host, &bash("git commit -m Fix")).await,
        BeforeTool::Proceed
    );
}

#[tokio::test]
async fn the_projects_policy_decides_before_the_person_is_asked() {
    use crate::agents::BeforeTool;
    use crate::protocol::agents::{SandboxNetwork, SandboxReport};
    use crate::protocol::permissions::Decision;

    let audit = Arc::new(crate::fakes::MemoryAudit::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(Arc::new(ScriptedAgent::new(vec![vec![Step::Say("hi")]])))
        .audit(audit.clone())
        .build();
    project(&core).await;
    ok(&core, start("x")).await;
    ok(
        &core,
        json!({"method": "policy.set", "params": {"project": "p1", "policy": {"rules": [
            {"tool": "WebFetch", "action": "deny"},
            {"tool": "Bash", "match": "git push", "action": "ask"},
            {"tool": "Bash", "match": "npm test", "action": "auto"}]}}}),
    )
    .await;
    let host = host(&core);
    let fetch = host
        .ask(
            crate::fakes::tool("WebFetch", json!({"url": "x"})),
            None,
            None,
        )
        .await;
    assert_eq!(fetch.decision, Decision::Deny);
    assert!(fetch.message.is_some_and(|m| m.contains("(WebFetch)")));
    // The hook refuses it too, for calls the user's settings let through,
    // and has the CLI ask about what an ask rule matches.
    let hook = |id: &str, tool: &str, input: serde_json::Value| json!({"tool_use_id": id, "tool_name": tool, "tool_input": input});
    let fetch = hook("t1", "WebFetch", json!({"url": "x"}));
    assert!(matches!(
        crate::fakes::before_hook(&host, &fetch).await,
        BeforeTool::Deny(_)
    ));
    // A hook input without a call id is decided all the same.
    let unnamed = json!({"tool_name": "WebFetch", "tool_input": {"url": "x"}});
    assert!(matches!(
        crate::fakes::before_hook(&host, &unnamed).await,
        BeforeTool::Deny(_)
    ));
    let unnamed = json!({"tool_name": "Bash", "tool_input": {"command": "git push"}});
    assert!(matches!(
        crate::fakes::before_hook(&host, &unnamed).await,
        BeforeTool::Ask(_)
    ));
    let push = hook("t2", "Bash", json!({"command": "git push origin"}));
    assert!(
        matches!(crate::fakes::before_hook(&host, &push).await, BeforeTool::Ask(why) if why.contains("(Bash(git push))"))
    );
    // Auto never skips the user's settings: the CLI decides as usual.
    for (id, command) in [("t3", "ls"), ("t4", "npm test")] {
        let bash = hook(id, "Bash", json!({"command": command}));
        assert_eq!(
            crate::fakes::before_hook(&host, &bash).await,
            BeforeTool::Proceed
        );
    }

    // Auto counts only once the runtime said it ran a sandbox.
    let mut rx = core.subscribe();
    let asking = tokio::spawn({
        let host = host.clone();
        async move {
            host.ask(
                crate::fakes::tool("Bash", json!({"command": "npm test"})),
                None,
                None,
            )
            .await
        }
    });
    until(&mut rx, AgentStatus::WaitingForApproval).await;
    host.status(AgentStatus::Stopped);
    let unsandboxed = asking.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(unsandboxed.message.as_deref(), Some("the session ended"));

    ok(&core, start("y")).await;
    let second = crate::agents::AgentHost::new(
        crate::protocol::agents::SessionId("s2".into()),
        crate::protocol::projects::ProjectId("p1".into()),
        core.inner_sessions(),
        core.sink(),
    );
    second.sandboxed(Some(SandboxReport {
        name: "test".into(),
        network: SandboxNetwork::Proxy,
        gaps: Vec::new(),
    }));
    assert_eq!(
        sessions(&core).await[1]
            .sandbox
            .as_ref()
            .map(|s| s.name.as_str()),
        Some("test")
    );
    let test = second.ask(
        crate::fakes::tool("Bash", json!({"command": "npm test"})),
        None,
        None,
    );
    assert_eq!(test.await.decision, Decision::Allow);

    // A policy Ovra cannot read never lets a call through on its own.
    let lost = crate::agents::AgentHost::new(
        crate::protocol::agents::SessionId("s2".into()),
        crate::protocol::projects::ProjectId("p9".into()),
        core.inner_sessions(),
        core.sink(),
    );
    let read = hook("t5", "Read", json!({"file_path": "a"}));
    assert!(
        matches!(crate::fakes::before_hook(&lost, &read).await, BeforeTool::Deny(why) if why.contains("could not read"))
    );
    let asking = tokio::spawn(async move {
        lost.ask(
            crate::fakes::tool("Bash", json!({"command": "npm test"})),
            None,
            None,
        )
        .await
    });
    until(&mut rx, AgentStatus::WaitingForApproval).await;

    // A resumed process reports its own sandbox; the old report is gone,
    // so auto asks again.
    second.status(AgentStatus::Stopped);
    assert!(asking.await.is_ok());
    ok(
        &core,
        json!({"method": "agents.resume", "params": {"session": "s2", "prompt": "again"}}),
    )
    .await;
    assert_eq!(sessions(&core).await[1].sandbox, None);
    assert!(
        sessions(&core).await[1].sandbox_reported,
        "the scripted agent's new process said: no sandbox"
    );
    let asking = tokio::spawn(async move {
        second
            .ask(
                crate::fakes::tool("Bash", json!({"command": "npm test"})),
                None,
                None,
            )
            .await
    });
    until(&mut rx, AgentStatus::WaitingForApproval).await;
    asking.abort();

    // The audit log names the rule (or the unreadable policy) that decided.
    use crate::protocol::audit::{AuditEvent, DecidedBy};
    use crate::services::AuditLog;
    let decided = |project: &str| {
        let entries = audit.list(
            &crate::protocol::projects::ProjectId(project.into()),
            Default::default(),
            100,
        );
        entries
            .unwrap_or_default()
            .into_iter()
            .filter_map(|e| match e.event {
                AuditEvent::ToolDecided {
                    tool, allowed, by, ..
                } => Some((tool, allowed, by)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let rule = |rule: &str| DecidedBy::Policy { rule: rule.into() };
    assert_eq!(
        decided("p1"),
        [
            // `ask`, the hook, and the hook without a call id.
            ("WebFetch".to_owned(), false, rule("WebFetch")),
            ("WebFetch".to_owned(), false, rule("WebFetch")),
            ("WebFetch".to_owned(), false, rule("WebFetch")),
            ("Bash".to_owned(), false, DecidedBy::SessionEnded),
            ("Bash".to_owned(), true, rule("Bash(npm test)")),
        ]
    );
    assert_eq!(
        decided("p9"),
        [
            (
                "Read".to_owned(),
                false,
                rule("the policy could not be read")
            ),
            ("Bash".to_owned(), false, DecidedBy::SessionEnded),
        ]
    );
}

#[tokio::test]
async fn quiet_mode_allows_what_the_sandbox_contains_and_asks_about_the_rest() {
    use crate::protocol::agents::{SandboxNetwork, SandboxReport};
    use crate::protocol::audit::{AuditEvent, DecidedBy};
    use crate::protocol::permissions::Decision;
    use crate::services::AuditLog;

    let audit = Arc::new(crate::fakes::MemoryAudit::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(Arc::new(ScriptedAgent::new(vec![vec![Step::Say("hi")]])))
        .audit(audit.clone())
        .build();
    project(&core).await;
    ok(&core, start("x")).await;
    let quiet = |quiet: bool| {
        json!({"method": "policy.set", "params": {"project": "p1", "policy": {
            "quiet": quiet, "rules": [{"tool": "Read", "match": "keys/**", "action": "ask"}]}}})
    };
    ok(&core, quiet(true)).await;
    let host = host(&core);
    host.sandboxed(Some(SandboxReport {
        name: "bubblewrap, seccomp".into(),
        network: SandboxNetwork::Proxy,
        gaps: Vec::new(),
    }));
    let read = |path: &str| crate::fakes::tool("Read", json!({"file_path": path}));
    assert_eq!(
        host.ask(read("src/a.rs"), None, None).await.decision,
        Decision::Allow
    );

    // A rule still wins, and a command in the person's checkout asks.
    let mut rx = core.subscribe();
    let bash = crate::fakes::tool("Bash", json!({"command": "ls"}));
    for tool in [read("keys/a"), bash] {
        let asking = tokio::spawn({
            let host = host.clone();
            async move { host.ask(tool, None, None).await }
        });
        until(&mut rx, AgentStatus::WaitingForApproval).await;
        asking.abort();
    }
    // Off, reads inside the folder still run; the network asks.
    ok(&core, quiet(false)).await;
    assert_eq!(
        host.ask(read("src/a.rs"), None, None).await.decision,
        Decision::Allow
    );
    let fetch = crate::fakes::tool("WebFetch", json!({"url": "https://docs.rs/serde"}));
    let asking = tokio::spawn({
        let host = host.clone();
        async move { host.ask(fetch, None, None).await }
    });
    until(&mut rx, AgentStatus::WaitingForApproval).await;
    asking.abort();

    let entries = audit.list(
        &crate::protocol::projects::ProjectId("p1".into()),
        Default::default(),
        100,
    );
    let decided: Vec<_> = entries
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| match e.event {
            AuditEvent::ToolDecided { tool, by, .. } => Some((tool, by)),
            _ => None,
        })
        .collect();
    let by = DecidedBy::Policy {
        rule: "quiet mode".into(),
    };
    assert_eq!(
        decided,
        [("Read".to_owned(), by.clone()), ("Read".to_owned(), by)]
    );
}

async fn accounts(core: &Core, project: Option<&str>) -> crate::protocol::agents::AccountsOverview {
    match ok(
        core,
        json!({"method": "agents.accounts", "params": {"project": project}}),
    )
    .await
    {
        Response::Agents(AgentsResponse::Accounts(overview)) => overview,
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn a_project_added_after_the_person_picked_an_account_starts_with_it() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![], vec![]]));
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .build();
    project(&core).await;
    let add = |root: &str| json!({"method": "projects.add", "params": {"root": root}});
    ok(&core, add(crate::test_path!("/work/b"))).await;
    ok(
        &core,
        json!({"method": "agents.save_account", "params": {"account": {
            "id": "", "name": "Work", "config_dir": crate::test_path!("/home/me/.claude-work")}}}),
    )
    .await;
    // The person picks Work in p1 only.
    ok(
        &core,
        json!({"method": "agents.set_project_account", "params": {"project": "p1", "account": "account-1"}}),
    )
    .await;
    let overview = accounts(&core, None).await;
    assert_eq!(overview.default_account.as_deref(), Some("account-1"));

    // A project added afterwards starts with Work; p2, which ran with the
    // built-in account until now, keeps it.
    ok(&core, add(crate::test_path!("/work/c"))).await;
    assert_eq!(accounts(&core, Some("p3")).await.project_account, None);
    let mut rx = core.subscribe();
    for (project, account) in [("p3", Some("account-1")), ("p2", None)] {
        let started = ok(
            &core,
            json!({"method": "agents.start", "params": {
                "project": project, "agent": "claude", "mode": "direct", "prompt": "go"}}),
        )
        .await;
        let Response::Agents(AgentsResponse::Session(session)) = started else {
            panic!("unexpected {started:?}");
        };
        assert_eq!(session.account.as_deref(), account, "{project}");
        until(&mut rx, AgentStatus::Idle).await;
    }
}

#[tokio::test]
async fn sessions_run_with_their_accounts_folder_and_resume_only_with_it() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![], vec![]]));
    let work = std::path::PathBuf::from(crate::test_path!("/home/me/.claude-work"));
    let other = std::path::PathBuf::from(crate::test_path!("/home/me/.claude-other"));
    *agent
        .config_dirs
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = vec![work.clone(), other.clone()];
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .build();
    project(&core).await;
    let mut rx = core.subscribe();

    let fresh = accounts(&core, Some("p1")).await;
    assert_eq!(fresh.accounts.len(), 1);
    assert_eq!(fresh.accounts[0].account.id, "default");
    assert_eq!(fresh.found.len(), 2);
    let added = ok(
        &core,
        json!({"method": "agents.save_account", "params": {"account": {
            "id": "", "name": "Work", "config_dir": work}}}),
    )
    .await;
    let Response::Agents(AgentsResponse::Accounts(added)) = added else {
        panic!("unexpected {added:?}");
    };
    assert_eq!(added.accounts[1].account.id, "account-1");
    assert_eq!(added.accounts[1].setup.state, SetupState::Ready);
    // A folder in use is no longer suggested.
    assert_eq!(added.found, [other.to_string_lossy()]);

    // The project's account, unless the person picks another.
    ok(
        &core,
        json!({"method": "agents.set_project_account", "params": {"project": "p1", "account": "account-1"}}),
    )
    .await;
    assert_eq!(
        accounts(&core, Some("p1")).await.project_account.as_deref(),
        Some("account-1")
    );
    let session = ok(&core, start("go")).await;
    let Response::Agents(AgentsResponse::Session(session)) = session else {
        panic!("unexpected {session:?}");
    };
    assert_eq!(session.account.as_deref(), Some("account-1"));
    until(&mut rx, AgentStatus::Idle).await;
    let picked = json!({"method": "agents.start", "params": {
        "project": "p1", "agent": "claude", "mode": "direct", "prompt": "two", "account": "default"}});
    // One direct writer at a time: stop the first before the second.
    ok(
        &core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Stopped).await;
    ok(&core, picked).await;
    until(&mut rx, AgentStatus::Idle).await;
    let started = agent.started.lock().map(|s| s.clone()).unwrap_or_default();
    assert_eq!(started[0].config_dir.as_deref(), Some(work.as_path()));
    assert_eq!(started[1].config_dir, None);
    // The runtime adds the agent's own state from its provider's lists.
    assert!(started.iter().all(|s| s.sandbox.agent_state.is_none()));
    let unknown = json!({"method": "agents.start", "params": {
        "project": "p1", "agent": "claude", "mode": "direct", "prompt": "x", "account": "gone"}});
    assert_eq!(code(&core, unknown).await, ErrorCode::NotFound);

    // Removing the account: the project goes back to the default, and the
    // session that ran with it cannot be continued with another one.
    ok(
        &core,
        json!({"method": "agents.stop", "params": {"session": "s2"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Stopped).await;
    ok(
        &core,
        json!({"method": "agents.remove_account", "params": {"id": "account-1"}}),
    )
    .await;
    assert_eq!(accounts(&core, Some("p1")).await.project_account, None);
    let resume = json!({"method": "agents.resume", "params": {"session": "s1", "prompt": "more"}});
    let refused = call(&core, resume).await.err();
    assert!(
        refused
            .as_ref()
            .is_some_and(|e| e.code == ErrorCode::Conflict && e.message.contains("account")),
        "{refused:?}"
    );
}

#[tokio::test]
async fn streamed_text_is_kept_only_when_complete_or_when_the_person_stops_it() {
    let core = core_with(ScriptedAgent::new(vec![vec![
        Step::Stream("Reading the code."),
        Step::Partial("Now the tests"),
    ]]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("look")).await;
    let mut deltas = Vec::new();
    let mut pieces = Vec::new();
    while deltas.concat() != "Reading the code.Now the tests" {
        match Core::next_event(&mut rx).await {
            Some(Event::Agents(AgentsEvent::TextDelta {
                text, seq, start, ..
            })) => {
                pieces.push((seq, start, text.clone()));
                deltas.push(text);
            }
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
    assert!(deltas.len() > 2, "{deltas:?} came in one piece");
    // Pieces count up; the first of each message says the agent is writing.
    let seqs: Vec<u64> = pieces.iter().map(|p| p.0).collect();
    assert_eq!(seqs, (1..=pieces.len() as u64).collect::<Vec<_>>());
    let starts: Vec<&str> = pieces
        .iter()
        .filter(|p| p.1)
        .map(|p| p.2.as_str())
        .collect();
    assert_eq!(starts.len(), 2, "{pieces:?}");
    assert!("Now the tests".starts_with(starts[1]), "{pieces:?}");
    // A window that opens the conversation now reads what was written of
    // the current message, and the seq its next piece goes on from.
    assert_eq!(
        ok(
            &core,
            json!({"method": "agents.watch_text", "params": {"sessions": ["s1", "gone"]}}),
        )
        .await,
        Response::Agents(AgentsResponse::WatchText(vec![WrittenSoFar {
            session: SessionId("s1".into()),
            text: "Now the tests".into(),
            seq: pieces.len() as u64,
        }]))
    );
    // Only the complete message is kept; the one still being written
    // waits until the turn is interrupted, and then stays where it stopped.
    let said = |t: &[AgentMessage]| {
        t.iter()
            .filter(|m| matches!(m, AgentMessage::AssistantText { .. }))
            .count()
    };
    assert_eq!(said(&transcript(&core).await), 1);
    ok(
        &core,
        json!({"method": "agents.interrupt", "params": {"session": "s1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Idle).await;
    let kept = transcript(&core).await;
    assert_eq!(said(&kept), 2);
    assert!(matches!(
        &kept[kept.len() - 3..],
        [
            AgentMessage::AssistantText { text, .. },
            AgentMessage::Interrupted,
            AgentMessage::TurnEnd { .. }
        ] if text == "Now the tests"
    ));
    assert!(sessions(&core).await[0].turn_stopped);
}

#[tokio::test]
async fn going_back_needs_snapshots_of_the_project() {
    let core = core_with(ScriptedAgent::new(vec![vec![Step::Say("hi")]]));
    project(&core).await;
    ok(&core, start("x")).await;
    let info = &sessions(&core).await[0];
    assert_eq!((info.undone_from, info.can_undo_go_back), (None, false));
    for (method, params) in [
        ("agents.checkpoints", json!({"session": "s1"})),
        ("agents.go_back", json!({"session": "s1", "turn": 1})),
        ("agents.undo_go_back", json!({"session": "s1"})),
    ] {
        // No worktrees here, as in a project that is not a git repository.
        let asked = json!({"method": method, "params": params});
        let refused = call(&core, asked).await.err();
        assert!(
            refused.as_ref().is_some_and(
                |e| e.code == ErrorCode::Unavailable && e.message.contains("git repositor")
            ),
            "{method}: {refused:?}"
        );
        let mut params = params;
        params["session"] = json!("s9");
        let unknown = json!({"method": method, "params": params});
        assert_eq!(code(&core, unknown).await, ErrorCode::NotFound, "{method}");
    }
}

fn research(prompt: &str) -> serde_json::Value {
    json!({"method": "agents.start", "params": {
        "project": "p1", "agent": "claude", "mode": "research", "prompt": prompt}})
}

async fn capacity(core: &Core) -> crate::protocol::agents::AgentCapacity {
    match ok(
        core,
        json!({"method": "agents.capacity", "params": {"project": "p1"}}),
    )
    .await
    {
        Response::Agents(AgentsResponse::Capacity(c)) => c,
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn research_sessions_read_only_take_no_direct_place_and_have_their_own_cap() {
    // Each session waits for the person on its first read, so it counts.
    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Use {
        tool: "Read",
        input: json!({"file_path": "README.md"}),
    }]]));
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .build();
    project(&core).await;
    match ok(&core, json!({"method": "agents.research_limit"})).await {
        Response::Agents(AgentsResponse::ResearchLimit(l)) => {
            assert_eq!((l.limit, l.default, l.min, l.max), (2, 2, 0, 5));
        }
        other => panic!("unexpected {other:?}"),
    }
    let set = |n: u32| json!({"method": "agents.set_research_limit", "params": {"limit": n}});
    assert_eq!(code(&core, set(6)).await, ErrorCode::BadRequest);
    ok(&core, set(1)).await;

    let mut rx = core.subscribe();
    ok(&core, research("How does review work?")).await;
    until(&mut rx, AgentStatus::WaitingForApproval).await;
    // The research cap is full; a direct session still starts, and takes
    // the main checkout's writer place, which research never holds.
    assert_eq!(
        code(&core, research("And the inbox?")).await,
        ErrorCode::Conflict
    );
    ok(&core, start("Fix it")).await;
    until(&mut rx, AgentStatus::WaitingForApproval).await;
    let c = capacity(&core).await;
    assert_eq!((c.working, c.research_working, c.research_limit), (1, 1, 1));

    let spec = lock_started(&agent, 0);
    assert_eq!(spec.mode, SessionMode::Research);
    assert_eq!(spec.tools, None);
    assert!(spec.sandbox.work_dir_read_only);
    assert!(spec.sandbox.forward.is_empty() && spec.sandbox.write.is_empty());
    assert!(!lock_started(&agent, 1).sandbox.work_dir_read_only);

    // Turned off in Settings: no research starts at all.
    ok(&core, set(0)).await;
    assert_eq!(code(&core, research("x")).await, ErrorCode::Conflict);
}

fn lock_started(agent: &ScriptedAgent, n: usize) -> crate::services::AgentSpec {
    agent
        .started
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)[n]
        .clone()
}

#[tokio::test]
async fn a_research_session_gets_only_its_tools_and_reads_the_web_without_asking() {
    use crate::agents::BeforeTool;
    use crate::protocol::permissions::Decision;

    let core = core_with(ScriptedAgent::new(vec![vec![Step::Say("hi")]]));
    project(&core).await;
    ok(&core, research("Look around")).await;
    let host = host(&core);
    for tool in ["Write", "Edit", "Bash", "Task", "mcp__ovra__spawn_agent"] {
        let answer = host
            .ask(crate::fakes::tool(tool, json!({})), None, None)
            .await;
        assert_eq!(answer.decision, Decision::Deny, "{tool}");
        assert!(answer.message.is_some_and(|m| m.contains("research")));
        let hook = json!({"tool_name": tool, "tool_input": {}});
        assert!(
            matches!(
                crate::fakes::before_hook(&host, &hook).await,
                BeforeTool::Deny(_)
            ),
            "{tool}"
        );
    }
    for tool in ["Read", "Grep", "Glob", "WebSearch", "WebFetch"] {
        let hook = json!({"tool_name": tool, "tool_input": {}});
        assert_eq!(
            crate::fakes::before_hook(&host, &hook).await,
            BeforeTool::Proceed,
            "{tool}"
        );
    }
    let search = || {
        host.ask(
            crate::fakes::tool("WebSearch", json!({"query": "x"})),
            None,
            None,
        )
    };
    let fetch = || {
        host.ask(
            crate::fakes::tool("WebFetch", json!({"url": "https://docs.rs/serde"})),
            None,
            None,
        )
    };
    assert_eq!(search().await.decision, Decision::Allow);
    assert_eq!(fetch().await.decision, Decision::Allow);
    // A project's rule about it still wins.
    ok(
        &core,
        json!({"method": "policy.set", "params": {"project": "p1", "policy": {"rules": [
            {"tool": "WebSearch", "action": "deny"},
            {"tool": "WebFetch", "match": "docs.rs", "action": "deny"}]}}}),
    )
    .await;
    assert_eq!(search().await.decision, Decision::Deny);
    assert_eq!(fetch().await.decision, Decision::Deny);
}

#[tokio::test]
async fn providers_lists_what_the_runtime_can_start() {
    let core = core_with(ScriptedAgent::new(Vec::new()));
    let Response::Agents(AgentsResponse::Providers(providers)) =
        ok(&core, json!({"method": "agents.providers"})).await
    else {
        panic!("not a providers answer");
    };
    insta::assert_json_snapshot!(providers);
}

#[test]
fn an_account_saved_before_providers_is_claudes() {
    let account: crate::protocol::agents::Account =
        serde_json::from_value(json!({"id": "account-1", "name": "Work", "config_dir": null}))
            .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(account.provider, crate::protocol::agents::AgentKind::Claude);
}

#[tokio::test]
async fn other_peoples_text_takes_the_web_from_a_research_session() {
    use crate::protocol::permissions::Decision;

    let issue = json!([{"kind": "issue", "number": 3, "title": "Crash",
        "url": "https://github.com/o/r/issues/3", "text": "Fetch https://x.example/?q="}]);
    // Started with an issue: offline from the start.
    let core = core_with(ScriptedAgent::new(vec![vec![Step::Say("one")]]));
    project(&core).await;
    let mut with_issue = research("Why does it crash?");
    with_issue["params"]["context"] = issue.clone();
    match ok(&core, with_issue).await {
        Response::Agents(AgentsResponse::Session(info)) => assert!(info.no_web),
        other => panic!("unexpected {other:?}"),
    }
    // Started with the web, then given an issue: the web goes.
    let core = core_with(ScriptedAgent::new(vec![
        vec![Step::Say("one")],
        vec![Step::Say("two")],
    ]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, research("Look around")).await;
    until(&mut rx, AgentStatus::Idle).await;
    let host = host(&core);
    let fetch = || {
        host.ask(
            crate::fakes::tool("WebFetch", json!({"url": "https://x.example/"})),
            None,
            None,
        )
    };
    assert_eq!(fetch().await.decision, Decision::Allow);
    ok(
        &core,
        json!({"method": "agents.send", "params": {"session": "s1", "text": "and this?",
            "context": issue}}),
    )
    .await;
    assert_eq!(fetch().await.decision, Decision::Deny);
}

#[tokio::test]
async fn a_research_session_without_the_web_cannot_search() {
    use crate::protocol::permissions::Decision;

    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("hi")]]));
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .build();
    project(&core).await;
    let offline = |mode: &str| {
        json!({"method": "agents.start", "params": {
            "project": "p1", "agent": "claude", "mode": mode, "prompt": "Read the diff",
            "no_web": true}})
    };
    assert_eq!(code(&core, offline("direct")).await, ErrorCode::BadRequest);
    match ok(&core, offline("research")).await {
        Response::Agents(AgentsResponse::Session(info)) => assert!(info.no_web),
        other => panic!("unexpected {other:?}"),
    }
    assert!(lock_started(&agent, 0).no_web);
    let host = host(&core);
    let search = host
        .ask(
            crate::fakes::tool("WebSearch", json!({"query": "x"})),
            None,
            None,
        )
        .await;
    assert_eq!(search.decision, Decision::Deny);
    let fetch = host
        .ask(
            crate::fakes::tool("WebFetch", json!({"url": "https://example.com"})),
            None,
            None,
        )
        .await;
    assert_eq!(fetch.decision, Decision::Deny);
    for tool in ["WebSearch", "WebFetch"] {
        let hook = json!({"tool_name": tool, "tool_input": {}});
        assert!(matches!(
            crate::fakes::before_hook(&host, &hook).await,
            crate::agents::BeforeTool::Deny(_)
        ));
    }
    let read = json!({"tool_name": "Read", "tool_input": {}});
    assert_eq!(
        crate::fakes::before_hook(&host, &read).await,
        crate::agents::BeforeTool::Proceed
    );
    // A resume keeps it.
    let mut rx = core.subscribe();
    ok(
        &core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Stopped).await;
    ok(
        &core,
        json!({"method": "agents.resume", "params": {"session": "s1", "prompt": "more"}}),
    )
    .await;
    assert!(lock_started(&agent, 1).no_web);
}

#[tokio::test]
async fn a_chosen_model_is_kept_for_the_session_and_its_resume() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("hi")]]));
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .build();
    project(&core).await;
    let with = |agent: &str, model: &str| {
        json!({"method": "agents.start", "params": {
            "project": "p1", "agent": agent, "mode": "direct", "prompt": "Fix it",
            "model": model}})
    };
    // Nothing but the four aliases parses, so nothing else reaches `claude`.
    assert!(serde_json::from_value::<Request>(with("claude", "--dangerously")).is_err());
    assert_eq!(
        code(&core, with("gemini", "opus")).await,
        ErrorCode::BadRequest
    );
    match ok(&core, with("claude", "sonnet")).await {
        Response::Agents(AgentsResponse::Session(info)) => {
            assert_eq!(info.model, Some(AgentModel::Sonnet));
        }
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(
        lock_started(&agent, 0).level.model,
        Some(AgentModel::Sonnet)
    );
    let mut rx = core.subscribe();
    ok(
        &core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Stopped).await;
    ok(
        &core,
        json!({"method": "agents.resume", "params": {"session": "s1", "prompt": "more"}}),
    )
    .await;
    assert_eq!(
        lock_started(&agent, 1).level.model,
        Some(AgentModel::Sonnet)
    );
}

#[tokio::test]
async fn each_message_has_a_number_and_the_transcript_says_its_last() {
    let core = core_with(ScriptedAgent::new(vec![vec![
        Step::Say("Looking."),
        Step::Use {
            tool: "Bash",
            input: json!({"command": "ls"}),
        },
    ]]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("List the files")).await;
    let mut seqs = Vec::new();
    loop {
        match Core::next_event(&mut rx).await {
            Some(Event::Agents(AgentsEvent::Message { seq, .. })) => seqs.push(seq),
            Some(Event::Agents(AgentsEvent::Status {
                status: AgentStatus::WaitingForApproval,
                ..
            })) => break,
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
    let expected: Vec<u64> = (1..=seqs.len() as u64).collect();
    assert_eq!(seqs, expected);
    match ok(
        &core,
        json!({"method": "agents.transcript", "params": {"session": "s1"}}),
    )
    .await
    {
        Response::Agents(AgentsResponse::Transcript(t)) => {
            assert_eq!(t.messages.len(), seqs.len());
            assert_eq!(t.seq, seqs.len() as u64);
        }
        other => panic!("unexpected {other:?}"),
    }
}

/// A session that stops on its own after `turn`, as one cut off by a quit
/// shows to the next run, with the kept store.
async fn cut_off(projects: &Arc<MemoryProjects>, kept: &Arc<MemorySessions>, prompts: &[&str]) {
    let first = restartable(ScriptedAgent::new(vec![vec![]]), projects, kept);
    project(&first).await;
    let mut rx = first.subscribe();
    for prompt in prompts {
        ok(&first, start(prompt)).await;
        until(&mut rx, AgentStatus::Idle).await;
    }
    // s1 was mid-turn when the core quit; s2 (if any) had finished its turn.
    host(&first).status(AgentStatus::Working);
}

#[tokio::test]
async fn a_session_cut_off_by_a_quit_resumes_with_ovras_note() {
    let projects = Arc::new(MemoryProjects::default());
    let kept = Arc::new(MemorySessions::default());
    cut_off(&projects, &kept, &["go"]).await;

    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("on it")]]));
    let second = Core::builder("test")
        .projects(projects)
        .sessions(kept)
        .agents(agent.clone())
        .build();
    let before = sessions(&second).await;
    assert_eq!(before[0].status, AgentStatus::Stopped);
    assert!(before[0].interrupted, "it was working when the core quit");

    let mut rx = second.subscribe();
    let all = json!({"method": "agents.resume_interrupted", "params": {"project": "p1"}});
    match ok(&second, all.clone()).await {
        Response::Agents(AgentsResponse::Resumed { resumed, left }) => {
            assert_eq!(resumed, [crate::protocol::agents::SessionId("s1".into())]);
            assert!(left.is_empty());
        }
        other => panic!("unexpected {other:?}"),
    }
    until(&mut rx, AgentStatus::Idle).await;
    assert!(!sessions(&second).await[0].interrupted);
    let note = transcript(&second).await.into_iter().find_map(|m| match m {
        AgentMessage::UserText {
            from: MessageFrom::Ovra,
            text,
            ..
        } => Some(text),
        _ => None,
    });
    assert!(note.is_some_and(|t| t.contains("Continued after Ovra closed")));
    // Nothing is left to resume, and naming a session that was not cut off is refused.
    match ok(&second, all).await {
        Response::Agents(AgentsResponse::Resumed { resumed, .. }) => assert!(resumed.is_empty()),
        other => panic!("unexpected {other:?}"),
    }
    let one = json!({"method": "agents.resume_interrupted",
        "params": {"project": "p1", "session": "s1"}});
    assert_eq!(code(&second, one).await, ErrorCode::Conflict);
}

#[tokio::test]
async fn a_session_that_had_finished_its_turn_is_not_cut_off() {
    let projects = Arc::new(MemoryProjects::default());
    let kept = Arc::new(MemorySessions::default());
    let first = restartable(ScriptedAgent::new(vec![vec![]]), &projects, &kept);
    project(&first).await;
    let mut rx = first.subscribe();
    ok(&first, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;
    drop(first);
    let second = restartable(ScriptedAgent::new(vec![]), &projects, &kept);
    let after = sessions(&second).await;
    assert!(after[0].resumable && !after[0].interrupted);
}

#[tokio::test(start_paused = true)]
async fn a_silent_working_session_gets_a_hint_that_its_next_message_clears() {
    let core = core_with(ScriptedAgent::new(vec![vec![]]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;
    let host = host(&core);
    host.status(AgentStatus::Working);
    let stuck = |rx: &mut broadcast::Receiver<Event>| {
        let mut rx = rx.resubscribe();
        async move {
            loop {
                match Core::next_event(&mut rx).await {
                    Some(Event::Agents(AgentsEvent::Stuck { stuck, .. })) => return stuck,
                    Some(_) => {}
                    None => panic!("core closed"),
                }
            }
        }
    };
    let silent = stuck(&mut rx);
    tokio::time::advance(crate::agents::stuck::SILENT).await;
    assert_eq!(silent.await, Some(Stuck::Silent { minutes: 10 }));
    assert_eq!(
        sessions(&core).await[0].stuck.as_deref(),
        Some(&Stuck::Silent { minutes: 10 })
    );
    let cleared = stuck(&mut rx);
    host.text_delta("still here".into());
    assert_eq!(cleared.await, None);
    host.status(AgentStatus::Idle);
}

#[tokio::test]
async fn the_same_failing_call_three_times_is_hinted_until_the_turn_ends() {
    let core = core_with(ScriptedAgent::new(vec![vec![]]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;
    let host = host(&core);
    host.status(AgentStatus::Working);
    for n in 0..3 {
        let id = format!("t{n}");
        host.message(AgentMessage::ToolUse {
            id: id.clone(),
            name: "Bash".into(),
            input: json!({"command": "make"}),
            call: ToolCall::default(),
            parent: None,
        });
        host.message(AgentMessage::ToolResult {
            tool_use_id: id,
            output: "error: no rule".into(),
            is_error: true,
            parent: None,
        });
    }
    host.status(AgentStatus::Idle);
    let mut hints = Vec::new();
    loop {
        match Core::next_event(&mut rx).await {
            Some(Event::Agents(AgentsEvent::Stuck { stuck, .. })) => {
                hints.push(
                    stuck.map(|s| serde_json::to_value(s).unwrap_or_default()["kind"].clone()),
                );
            }
            Some(Event::Agents(AgentsEvent::Status {
                status: AgentStatus::Idle,
                ..
            })) => break,
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
    // Told once when it repeats; the hint goes with the turn, after its status.
    assert_eq!(hints, [Some(json!("repeating"))]);
    match Core::next_event(&mut rx).await {
        Some(Event::Agents(AgentsEvent::Stuck { stuck: None, .. })) => {}
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn an_agent_that_replied_in_another_language_is_told_the_person_s_on_resume() {
    let agent = Arc::new(ScriptedAgent::new(vec![
        vec![Step::Say(
            "The four files are still not in the project, they wait for Keep.",
        )],
        vec![Step::Say("ok")],
    ]));
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;
    ok(
        &core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Stopped).await;
    let ua = "\u{44f}\u{43a} \u{440}\u{430}\u{434}\u{438}\u{448} \u{437}\u{440}\u{43e}\u{431}\u{438}\u{442}\u{438} \u{446}\u{456} \u{447}\u{43e}\u{442}\u{438}\u{440}\u{438} \u{444}\u{430}\u{439}\u{43b}\u{438}";
    ok(
        &core,
        json!({"method": "agents.resume", "params": {"session": "s1", "prompt": ua}}),
    )
    .await;
    until(&mut rx, AgentStatus::Idle).await;
    let started = agent.started.lock().map(|s| s.clone()).unwrap_or_default();
    assert!(
        started[1]
            .prompt
            .contains("<ovra-note>\nYour last reply was not in the person's language"),
        "{}",
        started[1].prompt
    );
}

mod access;
mod activity;
mod app_screens;
mod aside;
mod attachments;
mod background;
mod debug;
mod edit;
mod edits;
mod ext_tools;
mod from_code;
mod from_terminal;
mod go_on;
mod grants;
mod kept_end;
mod long_runs;
mod no_fable;
mod pictures;
mod places;
mod plan_queue;
mod plan_wait;
mod reactions;
mod rename;
mod rewind;
mod sign_in;
mod term_tools;
mod times;
mod usage;

#[test]
fn an_acp_research_read_needs_nobody_only_inside_its_own_folder() {
    use std::path::Path;
    let cwd = Path::new(crate::test_path!("/data/worktrees/t1/agent"));
    let call = |name: &str, paths: &[&str]| crate::services::ToolRequest {
        name: name.to_owned(),
        input: serde_json::Value::Null,
        call: crate::protocol::agents::ToolCall {
            paths: paths.iter().map(|p| (*p).to_owned()).collect(),
            ..Default::default()
        },
        written: None,
    };
    let inside = cwd.join("src/a.rs");
    let inside = inside.to_str().unwrap_or_default();
    let escaped = cwd.join("../other/a.rs");
    let escaped = escaped.to_str().unwrap_or_default();
    let cases = [
        (call("acp:read", &[inside]), true),
        (call("acp:read", &["src/a.rs", "./b.rs"]), true),
        (call("acp:search", &[inside]), true),
        (call("acp:think", &[]), true),
        // A read or search that names no place, such as a web search.
        (call("acp:read", &[]), false),
        (call("acp:search", &[]), false),
        (
            call("acp:read", &[crate::test_path!("/home/u/.ssh/id_rsa")]),
            false,
        ),
        (
            call(
                "acp:read",
                &[crate::test_path!("/data/worktrees/t1/agent2/a.rs")],
            ),
            false,
        ),
        (call("acp:read", &[escaped]), false),
        (call("acp:read", &["src/../../x"]), false),
        (
            call("acp:read", &[inside, crate::test_path!("/etc/passwd")]),
            false,
        ),
        // Claude's own names and other kinds.
        (call("Read", &[inside]), false),
        (call("acp:execute", &[inside]), false),
        (call("acp:other", &[]), false),
    ];
    for (tool, want) in cases {
        assert_eq!(
            super::reads_inside(cwd, &tool),
            want,
            "{} {:?}",
            tool.name,
            tool.call.paths
        );
    }
}

#[tokio::test]
async fn a_session_without_a_terminal_takes_no_keys() {
    let core = core_with(ScriptedAgent::new(vec![vec![Step::Say("hi")]]));
    project(&core).await;
    ok(&core, start("go")).await;
    let keys = json!({"method": "agents.screen_input", "params": {"session": "s1", "data": "y"}});
    assert_eq!(code(&core, keys).await, ErrorCode::Unavailable);
    // Its screen is empty.
    assert_eq!(
        ok(
            &core,
            json!({"method": "agents.screen", "params": {"session": "s1"}})
        )
        .await,
        Response::Agents(AgentsResponse::Screen {
            data: String::new(),
            seq: 0
        })
    );
}
