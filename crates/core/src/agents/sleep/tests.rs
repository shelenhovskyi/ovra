use std::sync::Arc;

use serde_json::json;
use tokio::sync::broadcast;

use super::{AFTER_MS, Sleep, tick};
use crate::Core;
use crate::fakes::{MemoryProjects, ScriptedAgent, Step};
use crate::protocol::agents::{AgentMessage, AgentStatus, AgentsEvent, AgentsResponse, SessionId};
use crate::protocol::{Event, Request, Response};

fn core_with(agent: &Arc<ScriptedAgent>) -> Core {
    Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .build()
}

async fn call(core: &Core, json: serde_json::Value) -> Response {
    let request: Request =
        serde_json::from_value(json).unwrap_or_else(|e| panic!("bad request: {e}"));
    core.handle(request)
        .await
        .unwrap_or_else(|e| panic!("request failed: {e}"))
}

fn s1() -> SessionId {
    SessionId("s1".into())
}

/// A session that said "one" and waits idle.
async fn idle(core: &Core) -> broadcast::Receiver<Event> {
    call(
        core,
        json!({"method": "projects.add", "params": {"root": crate::test_path!("/work/a")}}),
    )
    .await;
    let mut rx = core.subscribe();
    call(
        core,
        json!({"method": "agents.start", "params": {
            "project": "p1", "agent": "claude", "mode": "direct", "prompt": "go"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Idle).await;
    rx
}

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

fn asleep(core: &Core) -> bool {
    core.sessions()
        .find(&s1(), |s| matches!(s.session.sleep, Sleep::Asleep))
        .unwrap_or(false)
}

/// Lets the fake's stop reach the core.
async fn settle(core: &Core) {
    for _ in 0..100 {
        if asleep(core) {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("it never fell asleep");
}

fn statuses(rx: &mut broadcast::Receiver<Event>) -> Vec<AgentStatus> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|e| match e {
            Event::Agents(AgentsEvent::Status { status, .. }) => Some(status),
            _ => None,
        })
        .collect()
}

async fn said(core: &Core) -> Vec<String> {
    let Response::Agents(AgentsResponse::Transcript(t)) = call(
        core,
        json!({"method": "agents.transcript", "params": {"session": "s1"}}),
    )
    .await
    else {
        panic!("no transcript");
    };
    t.messages
        .into_iter()
        .filter_map(|m| match m {
            AgentMessage::UserText { text, .. } | AgentMessage::AssistantText { text, .. } => {
                Some(text)
            }
            _ => None,
        })
        .collect()
}

fn send(text: &str) -> serde_json::Value {
    json!({"method": "agents.send", "params": {"session": "s1", "text": text}})
}

fn started(agent: &ScriptedAgent) -> usize {
    agent
        .started
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .len()
}

fn later() -> u64 {
    crate::agents::now_ms() + AFTER_MS
}

#[tokio::test]
async fn an_agent_idle_an_hour_gives_its_process_back_and_its_next_message_starts_it_again() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("one")]]));
    let core = core_with(&agent);
    let mut rx = idle(&core).await;

    // Not before an hour has passed.
    tick(&core, crate::agents::now_ms());
    assert!(
        core.sessions()
            .find(&s1(), |s| s.process().is_some())
            .unwrap_or_else(|e| panic!("{e}"))
    );

    tick(&core, later());
    settle(&core).await;
    // Nobody hears of it: still idle, no stop.
    assert_eq!(statuses(&mut rx), []);
    let status = core
        .sessions()
        .find(&s1(), |s| s.status().clone())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(status, AgentStatus::Idle);

    call(&core, send("more")).await;
    let seen = until(&mut rx, AgentStatus::Idle).await;
    assert_eq!(
        seen,
        [
            AgentStatus::Starting,
            AgentStatus::Working,
            AgentStatus::Idle
        ]
    );
    // The fake plays its script from the start in each new process.
    assert_eq!(said(&core).await, ["go", "one", "more", "one"]);
    let started = agent.started.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(started.len(), 2);
    assert_eq!(started[1].resume.as_deref(), Some("scripted-s1"));
    assert_eq!(started[1].prompt, "more");
}

#[tokio::test]
async fn a_message_while_it_falls_asleep_starts_it_again_once_its_process_ended() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("one")]]));
    let core = core_with(&agent);
    let mut rx = idle(&core).await;

    tick(&core, later());
    // Before the process reported its end.
    call(&core, send("more")).await;
    until(&mut rx, AgentStatus::Idle).await;
    // The fake plays its script from the start in each new process.
    assert_eq!(said(&core).await, ["go", "one", "more", "one"]);
    assert_eq!(started(&agent), 2);
}

#[tokio::test]
async fn a_sleeping_agent_stops_as_any_other() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("one")]]));
    let core = core_with(&agent);
    let mut rx = idle(&core).await;
    tick(&core, later());
    settle(&core).await;

    call(
        &core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Stopped).await;
    assert!(!asleep(&core));
    assert_eq!(started(&agent), 1);
}

#[tokio::test]
async fn news_only_wakes_it_when_its_board_has_some() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("one")]]));
    let core = core_with(&agent);
    let mut rx = idle(&core).await;
    tick(&core, later());
    settle(&core).await;

    crate::agents::send(&core.agents_ctx(), s1(), Vec::new()).unwrap_or_else(|e| panic!("{e}"));
    assert!(asleep(&core));
    assert_eq!(statuses(&mut rx), []);
    assert_eq!(started(&agent), 1);
}
