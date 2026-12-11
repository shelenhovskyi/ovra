//! Side questions (`docs/specs/side-questions.md`).

use super::*;
use crate::fakes::wait;
use crate::protocol::agents::{AgentKind, Capabilities, ProviderInfo};

fn aside(question: &str) -> serde_json::Value {
    json!({"method": "agents.aside", "params": {"session": "s1", "question": question}})
}

fn core_of(agent: &Arc<ScriptedAgent>) -> Core {
    Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .build()
}

#[tokio::test]
async fn a_side_question_is_answered_while_the_turn_goes_on() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Use {
        tool: "Bash",
        input: json!({"command": "ls"}),
    }]]));
    let core = core_of(&agent);
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::WaitingForApproval).await;
    let before = transcript(&core).await;

    let answer = ok(&core, aside("what are you doing?")).await;
    assert_eq!(
        answer,
        Response::Agents(AgentsResponse::Aside {
            answer: "Aside: what are you doing?".into()
        })
    );
    // The session never sees it: same transcript, same turn.
    assert_eq!(transcript(&core).await, before);
    assert_eq!(
        sessions(&core).await[0].status,
        AgentStatus::WaitingForApproval
    );
    // It branches the session's own conversation, with nothing to act with.
    let asides = agent
        .asides
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let spec = &asides[0];
    assert_eq!(spec.resume.as_deref(), Some("scripted-s1"));
    assert_eq!(spec.prompt, "what are you doing?");
    assert_eq!(spec.tools, None);
    assert!(spec.servers.is_empty() && spec.images.is_empty() && spec.add_dirs.is_empty());
    assert!(spec.sandbox.work_dir_read_only);
    assert!(spec.sandbox.write.is_empty() && spec.sandbox.forward.is_empty());
    // No rule holds reads: it may read the project.
    assert_eq!(spec.policy, None);
    // Another one may follow once the first is answered.
    ok(&core, aside("and then?")).await;
}

#[tokio::test]
async fn a_rule_about_reads_leaves_a_side_question_without_them() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Use {
        tool: "Bash",
        input: json!({"command": "ls"}),
    }]]));
    let core = core_of(&agent);
    project(&core).await;
    ok(
        &core,
        json!({"method": "policy.set", "params": {"project": "p1", "policy": {"rules": [
            {"tool": "Read", "match": ".env", "action": "deny"}]}}}),
    )
    .await;
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::WaitingForApproval).await;
    ok(&core, aside("what is in .env?")).await;
    let asides = agent
        .asides
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    // The policy goes with it: the runtime then gives it no tool, since
    // its reads would never reach Ovra.
    assert!(asides[0].policy.is_some());
}

#[tokio::test]
async fn a_side_question_needs_a_running_task_and_a_question() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![]]));
    let core = core_of(&agent);
    project(&core).await;
    assert_eq!(code(&core, aside("?")).await, ErrorCode::NotFound);
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;
    assert_eq!(code(&core, aside("  ")).await, ErrorCode::BadRequest);
    ok(
        &core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Stopped).await;
    assert_eq!(
        code(&core, aside("still there?")).await,
        ErrorCode::Conflict
    );
    assert!(
        agent
            .asides
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
    );
}

#[tokio::test]
async fn an_agent_that_cannot_branch_gets_no_side_questions() {
    let claude = ProviderInfo {
        id: AgentKind::Claude,
        name: "Claude".into(),
        terminal: None,
        capabilities: Capabilities {
            approvals: true,
            enforced_policy: true,
            ..Capabilities::default()
        },
    };
    let agent = Arc::new(ScriptedAgent::new(vec![vec![]]).as_provider(claude));
    let core = core_of(&agent);
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;
    assert_eq!(code(&core, aside("?")).await, ErrorCode::Unavailable);
}

#[tokio::test]
async fn one_side_question_at_a_time_and_a_stop_ends_it() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![]]));
    let gate = Arc::new(tokio::sync::Notify::new());
    *agent.aside_gate.lock().unwrap_or_else(|e| e.into_inner()) = Some(gate.clone());
    let core = core_of(&agent);
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;
    // Idle is not running: the fake's next turn would start it.
    host(&core).status(AgentStatus::Working);

    let first = tokio::spawn({
        let core = core.clone();
        async move { call(&core, aside("one")).await }
    });
    wait::until("the first side question", || {
        !agent
            .asides
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
    })
    .await;
    assert_eq!(code(&core, aside("two")).await, ErrorCode::Conflict);
    gate.notify_one();
    assert!(matches!(
        first.await.ok(),
        Some(Ok(Response::Agents(AgentsResponse::Aside { .. })))
    ));

    // Answered: the next one may come; a stop ends it unanswered.
    let held = tokio::spawn({
        let core = core.clone();
        async move { call(&core, aside("three")).await }
    });
    wait::until("two side questions", || {
        agent.asides.lock().unwrap_or_else(|e| e.into_inner()).len() >= 2
    })
    .await;
    ok(
        &core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    let stopped = held.await.ok().and_then(|r| r.err()).map(|e| e.code);
    assert_eq!(stopped, Some(ErrorCode::Conflict));
}

#[tokio::test]
async fn a_side_question_of_a_full_access_task_stays_in_the_sandbox_and_reads_nothing() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Partial(
        "working on it",
    )]]));
    let core = core_of(&agent);
    project(&core).await;
    let mut rx = core.subscribe();
    let mut begin = start("go");
    begin["params"]["access"] = json!("full_access");
    ok(&core, begin).await;
    until(&mut rx, AgentStatus::Working).await;
    ok(&core, aside("where are you?")).await;
    let asides = agent
        .asides
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let spec = &asides[0];
    assert!(!spec.outside_sandbox);
    // Its reads would skip the "Always asks" list: it reads nothing.
    assert!(spec.policy.is_some());
}
