//! The router through the core: each provider's sessions reach its own
//! runtime, and the core refuses what a provider cannot do.

use std::sync::Arc;

use serde_json::json;

use super::AgentRuntimes;
use crate::Core;
use crate::fakes::{MemoryProjects, ScriptedAgent, Step};
use crate::protocol::agents::{AgentKind, AgentsResponse, Capabilities, ProviderInfo, SetupState};
use crate::protocol::{ErrorCode, ProtocolError, Request, Response};

/// An ACP agent as `ovra-acp-client` reports one: no enforced policy, no
/// IDE tools, no accounts, no research.
fn gemini() -> ProviderInfo {
    ProviderInfo {
        id: AgentKind::Gemini,
        name: "Gemini".to_owned(),
        terminal: None,
        capabilities: Capabilities {
            approvals: true,
            interrupt: true,
            text_deltas: true,
            ..Capabilities::default()
        },
    }
}

struct Fx {
    core: Core,
    claude: Arc<ScriptedAgent>,
    gemini: Arc<ScriptedAgent>,
}

async fn fx() -> Fx {
    let claude = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("hi")]]));
    let gemini = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("hello")]]).as_provider(gemini()));
    let runtimes = AgentRuntimes::new(vec![claude.clone(), gemini.clone()]);
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(Arc::new(runtimes))
        .build();
    call(
        &core,
        json!({"method": "projects.add", "params": {"root": crate::test_path!("/work/a")}}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e}"));
    Fx {
        core,
        claude,
        gemini,
    }
}

async fn call(core: &Core, json: serde_json::Value) -> Result<Response, ProtocolError> {
    let request: Request = serde_json::from_value(json).unwrap_or_else(|e| panic!("{e}"));
    core.handle(request).await
}

fn start(agent: &str, mode: &str) -> serde_json::Value {
    json!({"method": "agents.start", "params": {
        "project": "p1", "agent": agent, "mode": mode, "prompt": "fix it"}})
}

fn refused(result: Result<Response, ProtocolError>) -> ProtocolError {
    match result {
        Err(e) => e,
        Ok(r) => panic!("expected a refusal, got {r:?}"),
    }
}

#[tokio::test]
async fn providers_are_every_runtimes_in_order() {
    let f = fx().await;
    let Ok(Response::Agents(AgentsResponse::Providers(list))) =
        call(&f.core, json!({"method": "agents.providers"})).await
    else {
        panic!("no providers");
    };
    let ids: Vec<_> = list.iter().map(|p| p.id).collect();
    assert_eq!(ids, [AgentKind::Claude, AgentKind::Gemini]);
}

#[tokio::test]
async fn each_session_starts_in_its_providers_runtime() {
    let f = fx().await;
    call(&f.core, start("claude", "direct"))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(f.claude.started.lock().map(|s| s.len()).unwrap_or(0), 1);
    assert_eq!(f.gemini.started.lock().map(|s| s.len()).unwrap_or(0), 0);
}

#[tokio::test]
async fn a_provider_without_an_enforced_policy_works_only_in_its_own_copy() {
    let f = fx().await;
    let err = refused(call(&f.core, start("gemini", "direct")).await);
    assert_eq!(err.code, ErrorCode::Unavailable);
    assert!(err.message.contains("own copy"), "{}", err.message);
    // It reads only a worker's copy, for a second opinion.
    let err = refused(call(&f.core, start("gemini", "research")).await);
    assert!(err.message.contains("own copy"), "{}", err.message);
    assert!(
        f.gemini
            .started
            .lock()
            .map(|s| s.is_empty())
            .unwrap_or(false)
    );
    // Nothing was left behind: the project's direct place is free.
    call(&f.core, start("claude", "direct"))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
}

#[tokio::test]
async fn the_projects_switch_lets_an_agent_without_an_enforced_policy_into_the_folder() {
    let mut info = gemini();
    info.capabilities.folder_when_allowed = true;
    let claude = Arc::new(ScriptedAgent::new(Vec::new()));
    let gemini = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("hello")]]).as_provider(info));
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(Arc::new(AgentRuntimes::new(vec![claude, gemini.clone()])))
        .build();
    call(
        &core,
        json!({"method": "projects.add", "params": {"root": crate::test_path!("/work/a")}}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e}"));
    let err = refused(call(&core, start("gemini", "direct")).await);
    assert!(
        err.message.contains("allow it for this project"),
        "{}",
        err.message
    );
    let rule = json!({"tool": crate::agents::AGENTS_IN_FOLDER, "action": "auto"});
    call(
        &core,
        json!({"method": "policy.set", "params": {"project": "p1", "policy": {"rules": [rule]}}}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e}"));
    call(&core, start("gemini", "direct"))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let started = gemini.started.lock().map(|s| s.clone()).unwrap_or_default();
    assert_eq!(started.len(), 1);
    // It runs as the person: the runtime then lets it into the folder.
    assert!(started[0].outside_sandbox);
    // A deny rule wins over the switch.
    let rules = json!([rule, {"tool": crate::agents::AGENTS_IN_FOLDER, "action": "deny"}]);
    call(
        &core,
        json!({"method": "policy.set", "params": {"project": "p1", "policy": {"rules": rules}}}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e}"));
    let err = refused(call(&core, start("gemini", "direct")).await);
    assert!(
        err.message.contains("allow it for this project"),
        "{}",
        err.message
    );
}

#[tokio::test]
async fn the_switch_does_nothing_for_an_agent_whose_runtime_cannot_use_it() {
    let f = fx().await;
    let rule = json!({"tool": crate::agents::AGENTS_IN_FOLDER, "action": "auto"});
    call(
        &f.core,
        json!({"method": "policy.set", "params": {"project": "p1", "policy": {"rules": [rule]}}}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e}"));
    let err = refused(call(&f.core, start("gemini", "direct")).await);
    assert!(err.message.contains("own copy"), "{}", err.message);
    assert!(f.gemini.started.lock().is_ok_and(|s| s.is_empty()));
}

#[tokio::test]
async fn an_unknown_provider_is_refused_and_its_setup_is_broken() {
    let claude = Arc::new(ScriptedAgent::new(Vec::new()));
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(Arc::new(AgentRuntimes::new(vec![claude])))
        .build();
    call(
        &core,
        json!({"method": "projects.add", "params": {"root": crate::test_path!("/work/a")}}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e}"));
    let err = refused(call(&core, start("codex", "direct")).await);
    assert_eq!(err.code, ErrorCode::Unavailable);
    let Ok(Response::Agents(AgentsResponse::Setup(setup))) = call(
        &core,
        json!({"method": "agents.setup", "params": {"agent": "codex"}}),
    )
    .await
    else {
        panic!("no setup");
    };
    assert!(
        matches!(setup.state, SetupState::Broken { .. }),
        "{setup:?}"
    );
}

#[tokio::test]
async fn a_chosen_path_is_kept_per_provider() {
    let f = fx().await;
    call(
        &f.core,
        json!({"method": "agents.set_path", "params": {
            "agent": "gemini", "path": crate::test_path!("/opt/gemini")}}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e}"));
    let Ok(Response::Agents(AgentsResponse::Setup(setup))) = call(
        &f.core,
        json!({"method": "agents.setup", "params": {"agent": "claude"}}),
    )
    .await
    else {
        panic!("no setup");
    };
    assert_eq!(setup.path, None);
    let Ok(Response::Agents(AgentsResponse::Setup(setup))) = call(
        &f.core,
        json!({"method": "agents.setup", "params": {"agent": "gemini"}}),
    )
    .await
    else {
        panic!("no setup");
    };
    assert_eq!(
        setup.path.as_deref(),
        Some(crate::test_path!("/opt/gemini"))
    );
}

#[tokio::test]
async fn a_side_question_goes_to_its_providers_runtime() {
    use crate::services::AgentRuntime;
    let f = fx().await;
    call(
        &f.core,
        json!({"method": "agents.start", "params": {
            "project": "p1", "agent": "claude", "mode": "direct", "prompt": "go"}}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e}"));
    let started = f
        .claude
        .started
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let Some(mut spec) = started.into_iter().next() else {
        panic!("claude did not start");
    };
    spec.prompt = "why?".into();
    let runtimes = AgentRuntimes::new(vec![f.gemini.clone(), f.claude.clone()]);
    assert_eq!(
        runtimes.aside(spec.clone()).await.ok().as_deref(),
        Some("Aside: why?")
    );
    spec.agent = AgentKind::Codex;
    let refused = runtimes.aside(spec).await.err().map(|e| e.code);
    assert_eq!(refused, Some(ErrorCode::Unavailable));
}

#[tokio::test]
async fn a_one_shot_question_goes_to_its_providers_runtime() {
    use crate::services::AgentRuntime;
    let f = fx().await;
    call(
        &f.core,
        json!({"method": "agents.start", "params": {
            "project": "p1", "agent": "claude", "mode": "direct", "prompt": "go"}}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e}"));
    let started = f
        .claude
        .started
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let Some(mut spec) = started.into_iter().next() else {
        panic!("claude did not start");
    };
    *f.claude.once.lock().unwrap_or_else(|e| e.into_inner()) = Some("Named".into());
    let runtimes = AgentRuntimes::new(vec![f.gemini.clone(), f.claude.clone()]);
    assert_eq!(
        runtimes.ask_once(spec.clone()).await.ok().as_deref(),
        Some("Named")
    );
    spec.agent = AgentKind::Codex;
    let refused = runtimes.ask_once(spec).await.err().map(|e| e.code);
    assert_eq!(refused, Some(ErrorCode::Unavailable));
}

#[tokio::test]
async fn gemini_gives_no_second_opinion_on_the_main_checkout() {
    use crate::fakes::MemoryWorktrees;
    let root = crate::test_path!("/work/a");
    let claude = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("hi")]]));
    let gemini = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("hello")]]).as_provider(gemini()));
    let wt = Arc::new(MemoryWorktrees::default());
    wt.put(root, "a.rs", "one\n");
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(Arc::new(AgentRuntimes::new(vec![claude, gemini.clone()])))
        .worktrees(wt.clone())
        .build();
    let mut rx = core.subscribe();
    call(
        &core,
        json!({"method": "projects.add", "params": {"root": root}}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e}"));
    call(&core, start("claude", "direct"))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    while let Some(event) = Core::next_event(&mut rx).await {
        if let crate::protocol::Event::Agents(crate::protocol::agents::AgentsEvent::Status {
            status: crate::protocol::agents::AgentStatus::Idle,
            ..
        }) = event
        {
            break;
        }
    }
    wt.put(root, "a.rs", "one\ntwo\n");
    let Ok(Response::Review(crate::protocol::review::ReviewResponse::List(items))) = call(
        &core,
        json!({"method": "review.list", "params": {"project": "p1"}}),
    )
    .await
    else {
        panic!("no review list");
    };
    let opinion = json!({"method": "agents.start", "params": {
        "project": "p1", "agent": "gemini", "mode": "research", "prompt": "x",
        "no_web": true, "review": items[0].id}});
    let err = refused(call(&core, opinion).await);
    assert_eq!(err.code, ErrorCode::Unavailable);
    assert!(err.message.contains("own copy"), "{}", err.message);
    assert!(gemini.started.lock().map(|s| s.is_empty()).unwrap_or(false));
}
