//! One agent in its own copy: a task with one worker and no coordinator
//! (`docs/specs/more-agents.md`).

use super::*;
use crate::fakes::wait;
use crate::protocol::agents::{AgentKind, Capabilities, ProviderInfo};
use crate::services::ProjectStore;

fn solo(agent: &str, prompt: &str) -> serde_json::Value {
    json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": prompt, "agent": agent, "solo": true}})
}

async fn start_solo(core: &Core, agent: &str) -> Task {
    match ok(core, solo(agent, "fix the typo")).await {
        Response::Orchestration(OrchestrationResponse::Task(task)) => *task,
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn one_agent_works_in_its_own_worktree_and_is_reviewed_like_a_worker() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let commits = f.wt.commit_count();
    let task = start_solo(&f.core, "claude").await;
    // The snapshot that proves a repository is the one its copy starts from.
    assert_eq!(f.wt.commit_count(), commits + 1, "one snapshot");
    assert_eq!(task.coordinator, None);
    let [worker] = task.workers.as_slice() else {
        panic!("one worker: {task:?}");
    };
    assert_eq!(worker.name, "agent");
    assert_eq!(worker.branch, format!("ovra/{}/agent", task.id.0));
    until(&mut rx, &worker.session.0, AgentStatus::Idle).await;
    // The person's prompt, as the person's.
    let first = transcript(&f.core, &worker.session.0).await;
    assert!(
        matches!(first.first(), Some(AgentMessage::UserText { text, from: MessageFrom::Person, .. }) if text == "fix the typo"),
        "{first:?}"
    );
    let started = f
        .agent
        .started
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
    assert_eq!(started.len(), 1, "no coordinator started");
    assert_eq!(started[0].mode, SessionMode::Isolated);
    assert_eq!(started[0].cwd, PathBuf::from(&worker.worktree));

    f.wt.put(&worker.worktree, "a.rs", "one\ntwo\n");
    let items = reviews(&f.core).await;
    assert_eq!(items.len(), 1);
    let approve = approval(&f.core, &items[0].id.0, json!(null)).await;
    ok(&f.core, approve).await;
    assert_eq!(
        f.wt.files(ROOT).get("a.rs").map(String::as_str),
        Some("one\ntwo\n")
    );

    // Listed once, with no coordinator to tell.
    let Response::Orchestration(OrchestrationResponse::List(tasks)) = ok(
        &f.core,
        json!({"method": "orchestration.list", "params": {"project": "p1"}}),
    )
    .await
    else {
        panic!("no list");
    };
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].coordinator, None);
}

#[tokio::test]
async fn one_agent_can_plan_first() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let mut first = solo("claude", "fix the typo");
    first["params"]["plan_first"] = json!(true);
    let Response::Orchestration(OrchestrationResponse::Task(task)) = ok(&f.core, first).await
    else {
        panic!("no task");
    };
    let session = task.workers[0].session.clone();
    until(&mut rx, &session.0, AgentStatus::Idle).await;
    let said = transcript(&f.core, &session.0).await;
    assert!(
        said.iter().any(
            |m| matches!(m, AgentMessage::UserText { text, from: MessageFrom::Ovra, .. }
            if text.starts_with("Plan first:"))
        ),
        "{said:?}"
    );
    let list = json!({"method": "agents.list", "params": {"project": "p1"}});
    let Response::Agents(crate::protocol::agents::AgentsResponse::List(list)) =
        ok(&f.core, list).await
    else {
        panic!("no list");
    };
    assert!(list.iter().any(|s| s.id == session && s.planning));
}

#[tokio::test]
async fn stopping_its_task_stops_the_agent() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let task = start_solo(&f.core, "claude").await;
    let session = task.workers[0].session.clone();
    until(&mut rx, &session.0, AgentStatus::Idle).await;
    ok(
        &f.core,
        json!({"method": "orchestration.stop", "params": {"task": task.id.0}}),
    )
    .await;
    until(&mut rx, &session.0, AgentStatus::Stopped).await;
}

/// Every event background runs got so far, as `event` and `ended`.
fn sent(f: &Fx) -> Vec<(String, Option<String>)> {
    f.servers
        .jobs()
        .iter()
        .flat_map(|job| {
            serde_json::from_slice::<Vec<serde_json::Value>>(&job.input).unwrap_or_default()
        })
        .map(|e| {
            (
                e["event"].as_str().unwrap_or_default().to_owned(),
                e["ended"].as_str().map(str::to_owned),
            )
        })
        .collect()
}

#[tokio::test]
async fn background_extensions_hear_when_a_task_starts_and_ends() {
    let f = fx(say()).await;
    let config = crate::protocol::agents::ProjectAgentConfig {
        fingerprint: "f".into(),
        items: Vec::new(),
    };
    let trusted = f
        .projects
        .set_trusted(&ProjectId("p1".into()), Some(config));
    assert!(trusted.is_ok());
    let folder = crate::test_path!("/picked/beat");
    let manifest = json!({
        "id": "acme.beat", "name": "Beat", "version": "1.0.0",
        "background": {
            "events": ["task.started", "task.ended"],
            "run": { "entry": "beat.js", "interpreter": "node" }
        }
    });
    let files = [
        ("ovra-extension.json", manifest.to_string()),
        ("beat.js", String::new()),
    ];
    let files: Vec<(&str, &[u8])> = files.iter().map(|(n, t)| (*n, t.as_bytes())).collect();
    f.ext.put_folder(folder, &files);
    let Response::Ext(crate::protocol::ext::ExtResponse::Inspected(seen)) = ok(
        &f.core,
        json!({"method": "ext.inspect", "params": {"folder": folder}}),
    )
    .await
    else {
        panic!("not inspected");
    };
    ok(
        &f.core,
        json!({"method": "ext.add", "params": {"folder": folder, "hash": seen.hash}}),
    )
    .await;
    let mut rx = f.core.subscribe();
    let task = start_solo(&f.core, "claude").await;
    let session = task.workers[0].session.clone();
    until(&mut rx, &session.0, AgentStatus::Idle).await;
    let done = ("task.ended".to_owned(), Some("done".to_owned()));
    wait::until("the done note sent", || sent(&f).contains(&done)).await;
    assert_eq!(sent(&f)[0], ("task.started".to_owned(), None));
    ok(
        &f.core,
        json!({"method": "orchestration.stop", "params": {"task": task.id.0}}),
    )
    .await;
    let stopped = ("task.ended".to_owned(), Some("stopped".to_owned()));
    wait::until("the stopped note sent", || sent(&f).contains(&stopped)).await;
}

#[tokio::test]
async fn a_provider_without_an_enforced_policy_runs_in_its_own_copy() {
    let gemini = ProviderInfo {
        id: AgentKind::Gemini,
        name: "Gemini".into(),
        terminal: None,
        capabilities: Capabilities {
            approvals: true,
            ..Capabilities::default()
        },
    };
    let agent = Arc::new(ScriptedAgent::new(say()).as_provider(gemini));
    let wt = Arc::new(MemoryWorktrees::default());
    wt.put(ROOT, "a.rs", "one\n");
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .worktrees(wt)
        .worktrees_dir(PathBuf::from(WORKTREES))
        .build();
    ok(
        &core,
        json!({"method": "projects.add", "params": {"root": ROOT}}),
    )
    .await;
    let direct = json!({"method": "agents.start", "params": {
        "project": "p1", "agent": "gemini", "mode": "direct", "prompt": "x"}});
    assert_eq!(code(call(&core, direct).await), ErrorCode::Unavailable);
    let plan = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "x", "agent": "gemini"}});
    assert_eq!(code(call(&core, plan).await), ErrorCode::Unavailable);
    // Ovra cannot refuse its file changes, so it cannot plan first.
    let mut first = solo("gemini", "x");
    first["params"]["plan_first"] = json!(true);
    assert_eq!(code(call(&core, first).await), ErrorCode::Unavailable);
    let task = start_solo(&core, "gemini").await;
    let started = agent.started.lock().map(|s| s.clone()).unwrap_or_default();
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].agent, AgentKind::Gemini);
    assert_eq!(started[0].mode, SessionMode::Isolated);
    // Its IDE tools wait for the bridge: it runs without them.
    assert_eq!(started[0].tools, None);
    assert_eq!(task.workers.len(), 1);
}

#[tokio::test]
async fn claude_in_a_terminal_runs_only_in_its_own_copy_without_ide_tools() {
    // `docs/specs/claude-terminal-fallback.md`: Claude asks in its own
    // terminal there, so the core counts it as an agent without an
    // enforced policy.
    let terminal = Capabilities {
        resume: true,
        accounts: true,
        ..Capabilities::default()
    };
    let claude = ProviderInfo {
        id: AgentKind::Claude,
        name: "Claude".into(),
        terminal: Some(terminal),
        capabilities: Capabilities {
            approvals: true,
            enforced_policy: true,
            ide_tools: true,
            read_only_role: true,
            ..Capabilities::default()
        },
    };
    let agent = Arc::new(ScriptedAgent::new(say()).as_provider(claude));
    let wt = Arc::new(MemoryWorktrees::default());
    wt.put(ROOT, "a.rs", "one\n");
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .worktrees(wt)
        .worktrees_dir(PathBuf::from(WORKTREES))
        .build();
    ok(
        &core,
        json!({"method": "projects.add", "params": {"root": ROOT}}),
    )
    .await;
    let mut rx = core.subscribe();
    let on = ok(
        &core,
        json!({"method": "agents.set_terminal", "params": {"on": true}}),
    )
    .await;
    assert_eq!(on, Response::Agents(AgentsResponse::Terminal { on: true }));
    assert!(matches!(
        Core::next_event(&mut rx).await,
        Some(Event::Agents(AgentsEvent::TerminalChanged { on: true }))
    ));
    let Response::Agents(AgentsResponse::Providers(list)) =
        ok(&core, json!({"method": "agents.providers"})).await
    else {
        panic!("no providers");
    };
    assert_eq!(list[0].capabilities, terminal);

    let direct = json!({"method": "agents.start", "params": {
        "project": "p1", "agent": "claude", "mode": "direct", "prompt": "x"}});
    assert_eq!(code(call(&core, direct).await), ErrorCode::Unavailable);
    let plan = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "x", "agent": "claude"}});
    assert_eq!(code(call(&core, plan).await), ErrorCode::Unavailable);
    let mut first = solo("claude", "x");
    first["params"]["plan_first"] = json!(true);
    assert_eq!(code(call(&core, first).await), ErrorCode::Unavailable);

    let task = start_solo(&core, "claude").await;
    let started = agent.started.lock().map(|s| s.clone()).unwrap_or_default();
    assert_eq!(started.len(), 1);
    assert!(started[0].terminal);
    // Its hook decides from the project's policy alone.
    assert!(started[0].policy.is_some());
    assert_eq!(started[0].mode, SessionMode::Isolated);
    assert_eq!(started[0].tools, None);
    let session = &task.workers[0].session;
    let Response::Agents(AgentsResponse::List(list)) = ok(
        &core,
        json!({"method": "agents.list", "params": {"project": "p1"}}),
    )
    .await
    else {
        panic!("no sessions");
    };
    assert!(list.iter().any(|s| &s.id == session && s.terminal));
    // Its screen: kept for a late client, and what the person types.
    let screen = |core: &Core| {
        let request = json!({"method": "agents.screen", "params": {"session": session}});
        let core = core.clone();
        async move { ok(&core, request).await }
    };
    assert_eq!(
        screen(&core).await,
        Response::Agents(AgentsResponse::Screen {
            data: "> ".into(),
            seq: 1
        })
    );
    ok(
        &core,
        json!({"method": "agents.screen_input", "params": {"session": session, "data": "y"}}),
    )
    .await;
    ok(
        &core,
        json!({"method": "agents.screen_resize", "params": {"session": session, "size": {"cols": 80, "rows": 24}}}),
    )
    .await;
    assert_eq!(
        screen(&core).await,
        Response::Agents(AgentsResponse::Screen {
            data: "> y".into(),
            seq: 2
        })
    );

    // Only the person on the computer writes into it: Claude may be asking
    // there. No phone, no queue, no side question over `claude -p`.
    let send = json!({"method": "agents.send", "params": {"session": session, "text": "yes"}});
    let phone = core.connect_phone("phone");
    let request = serde_json::from_value(send.clone()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        phone.handle(request).await.err().map(|e| e.code),
        Some(ErrorCode::Forbidden)
    );
    let queue = json!({"method": "agents.queue", "params": {"session": session, "text": "later"}});
    assert_eq!(code(call(&core, queue).await), ErrorCode::Unavailable);
    let aside =
        json!({"method": "agents.aside", "params": {"session": session, "question": "why?"}});
    assert_eq!(code(call(&core, aside).await), ErrorCode::Unavailable);
    ok(&core, send).await;
    // The person's words may carry Ovra's notes; Ovra or another agent
    // alone never writes there.
    let ctx = core.agents_ctx();
    let id = session.clone();
    let note = |from| ("note".to_owned(), from);
    assert!(
        crate::agents::send(
            &ctx,
            id.clone(),
            vec![
                ("ok".to_owned(), MessageFrom::Person),
                note(MessageFrom::Ovra)
            ]
        )
        .is_ok()
    );
    for alone in [
        vec![note(MessageFrom::Ovra)],
        vec![
            ("ok".to_owned(), MessageFrom::Person),
            note(MessageFrom::Coordinator),
        ],
    ] {
        let refused = crate::agents::send(&ctx, id.clone(), alone)
            .err()
            .map(|e| e.code);
        assert_eq!(refused, Some(ErrorCode::Unavailable));
    }

    // Off again: the usual start, with everything.
    ok(
        &core,
        json!({"method": "agents.set_terminal", "params": {"on": false}}),
    )
    .await;
    assert_eq!(
        ok(&core, json!({"method": "agents.terminal"})).await,
        Response::Agents(AgentsResponse::Terminal { on: false })
    );
    let Response::Agents(AgentsResponse::Providers(list)) =
        ok(&core, json!({"method": "agents.providers"})).await
    else {
        panic!("no providers");
    };
    assert!(list[0].capabilities.enforced_policy);
}

#[tokio::test]
async fn one_agent_needs_a_repository_and_leaves_no_task_when_it_cannot_start() {
    let f = fx(say()).await;
    let other = crate::test_path!("/work/plain");
    ok(
        &f.core,
        json!({"method": "projects.add", "params": {"root": other}}),
    )
    .await;
    let plain = json!({"method": "orchestration.start", "params": {
        "project": "p2", "prompt": "x", "solo": true}});
    let err = call(&f.core, plain).await.err();
    assert!(err.is_some_and(|e| e.message.contains("Separate copy")));
    // An unknown provider is refused once its worktree was made: nothing stays.
    assert_eq!(
        code(call(&f.core, solo("codex", "x")).await),
        ErrorCode::Unavailable
    );
    let Response::Orchestration(OrchestrationResponse::List(tasks)) = ok(
        &f.core,
        json!({"method": "orchestration.list", "params": {"project": "p1"}}),
    )
    .await
    else {
        panic!("no list");
    };
    assert!(tasks.is_empty(), "{tasks:?}");
}

#[tokio::test]
async fn after_a_restart_the_agent_resumes_in_its_own_copy_as_a_worker() {
    let projects = Arc::new(MemoryProjects::default());
    let kept = Arc::new(crate::fakes::MemorySessions::default());
    let wt = Arc::new(MemoryWorktrees::default());
    wt.put(ROOT, "a.rs", "one\n");
    let build = |agent: &Arc<ScriptedAgent>| {
        Core::builder("test")
            .projects(projects.clone())
            .sessions(kept.clone())
            .agents(agent.clone())
            .worktrees(wt.clone())
            .worktrees_dir(PathBuf::from(WORKTREES))
            .build()
    };
    let before = build(&Arc::new(ScriptedAgent::new(say())));
    ok(
        &before,
        json!({"method": "projects.add", "params": {"root": ROOT}}),
    )
    .await;
    let mut rx = before.subscribe();
    let task = start_solo(&before, "claude").await;
    let worker = task.workers[0].clone();
    until(&mut rx, &worker.session.0, AgentStatus::Idle).await;
    drop(before);

    let agent = Arc::new(ScriptedAgent::new(say()));
    let after = build(&agent);
    let mut rx = after.subscribe();
    let send = json!({"method": "agents.resume", "params": {
        "session": worker.session.0, "prompt": "go on"}});
    ok(&after, send).await;
    until(&mut rx, &worker.session.0, AgentStatus::Idle).await;
    let resumed = agent.started.lock().map(|s| s[0].clone());
    let resumed = resumed.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(resumed.cwd, PathBuf::from(&worker.worktree));
    assert_eq!(resumed.tools, Some(ToolRole::Worker));
}

#[tokio::test]
async fn one_agent_runs_with_the_projects_account() {
    let f = fx(say()).await;
    let work = crate::test_path!("/home/me/.claude-work");
    ok(
        &f.core,
        json!({"method": "agents.save_account", "params": {"account": {
            "id": "", "name": "Work", "config_dir": work}}}),
    )
    .await;
    ok(
        &f.core,
        json!({"method": "agents.set_project_account", "params": {"project": "p1", "account": "account-1"}}),
    )
    .await;
    start_solo(&f.core, "claude").await;
    let started = f.agent.started.lock().map(|s| s.clone());
    let started = started.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        started[0].config_dir.as_deref(),
        Some(std::path::Path::new(work))
    );
}

#[tokio::test]
async fn stopping_while_its_copy_is_made_keeps_the_agent_from_starting() {
    let f = fx(say()).await;
    let (open, gate) = tokio::sync::oneshot::channel();
    *f.wt.create_gate.lock().unwrap_or_else(|e| e.into_inner()) = Some(gate);
    let core = f.core.clone();
    let starting = tokio::spawn(async move { call(&core, solo("claude", "x")).await });
    // The task is listed while its copy is made.
    let id = wait::until_some_async("the task listed", async || {
        let list = ok(
            &f.core,
            json!({"method": "orchestration.list", "params": {"project": "p1"}}),
        )
        .await;
        if let Response::Orchestration(OrchestrationResponse::List(tasks)) = list
            && let Some(task) = tasks.first()
        {
            return Some(task.id.0.clone());
        }
        None
    })
    .await;
    ok(
        &f.core,
        json!({"method": "orchestration.stop", "params": {"task": id}}),
    )
    .await;
    let _ = open.send(());
    let task = starting.await.unwrap_or_else(|e| panic!("{e}"));
    let Ok(Response::Orchestration(OrchestrationResponse::Task(task))) = task else {
        panic!("unexpected {task:?}");
    };
    let started = f.agent.started.lock().map(|s| s.len()).unwrap_or(0);
    assert_eq!(started, 0, "the stopped agent never ran");
    let session = task.workers[0].session.clone();
    let stopped = f
        .core
        .sessions()
        .find(&session, |s| s.status().is_ended())
        .unwrap_or(false);
    assert!(stopped, "its session ended");
}

#[tokio::test]
async fn attempts_try_one_prompt_in_their_own_copies_up_to_three() {
    let f = fx(say()).await;
    let first = start_solo(&f.core, "claude").await;
    assert_eq!(first.attempt_of, None);
    let again = |of: &str| {
        json!({"method": "orchestration.start", "params": {
            "project": "p1", "prompt": "fix the typo", "solo": true, "attempt_of": of}})
    };
    let Response::Orchestration(OrchestrationResponse::Task(second)) =
        ok(&f.core, again(&first.id.0)).await
    else {
        panic!("no task");
    };
    assert_eq!(second.attempt_of, Some(first.id.clone()));
    assert_ne!(second.workers[0].worktree, first.workers[0].worktree);
    assert_ne!(second.workers[0].branch, first.workers[0].branch);
    // An attempt at an attempt, or a fourth one, is refused.
    assert_eq!(
        code(call(&f.core, again(&second.id.0)).await),
        ErrorCode::BadRequest
    );
    ok(&f.core, again(&first.id.0)).await;
    assert_eq!(
        code(call(&f.core, again(&first.id.0)).await),
        ErrorCode::Conflict
    );
    // Only one agent in its own copy has attempts.
    let plan = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "x", "attempt_of": first.id.0}});
    assert_eq!(code(call(&f.core, plan).await), ErrorCode::BadRequest);
    let Response::Orchestration(OrchestrationResponse::List(tasks)) = ok(
        &f.core,
        json!({"method": "orchestration.list", "params": {"project": "p1"}}),
    )
    .await
    else {
        panic!("no list");
    };
    let of: Vec<_> = tasks.iter().map(|t| t.attempt_of.clone()).collect();
    assert_eq!(of, [None, Some(first.id.clone()), Some(first.id.clone())]);
}

#[tokio::test]
async fn an_attempt_needs_a_known_first_attempt() {
    let f = fx(say()).await;
    let again = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "x", "solo": true, "attempt_of": "t9"}});
    assert_eq!(code(call(&f.core, again).await), ErrorCode::NotFound);
    let plan = json!({"method": "orchestration.start", "params": {"project": "p1", "prompt": "x"}});
    let Response::Orchestration(OrchestrationResponse::Task(task)) = ok(&f.core, plan).await else {
        panic!("no task");
    };
    let again = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "x", "solo": true, "attempt_of": task.id.0}});
    assert_eq!(code(call(&f.core, again).await), ErrorCode::BadRequest);
}

#[tokio::test]
async fn an_agent_in_its_own_copy_gets_the_images_once_its_worktree_is_ready() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    f.fs.put_bytes(
        std::path::Path::new(ROOT),
        "docs/shot.png",
        b"\x89PNG\r\n\x1a\nxy",
    );
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "what is wrong", "agent": "claude", "solo": true,
        "context": [{"kind": "image", "path": "docs/shot.png"}]}});
    let Response::Orchestration(OrchestrationResponse::Task(task)) = ok(&f.core, start).await
    else {
        panic!("no task");
    };
    until(&mut rx, &task.workers[0].session.0, AgentStatus::Idle).await;
    let started = f
        .agent
        .started
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].mode, SessionMode::Isolated);
    assert_eq!(
        started[0]
            .images
            .iter()
            .map(|i| i.media_type)
            .collect::<Vec<_>>(),
        ["image/png"]
    );
}

/// ADR 0042 stage 2: a task's changes reach its journal in the shadow,
/// the graph's "working" agrees with today's rule, and after a restart the
/// journal goes on where it was.
#[tokio::test]
async fn a_solo_task_is_written_into_its_graph_journal_across_a_restart() {
    use super::super::graph::{NodeState, replay};
    use super::super::shadow::{DIFFERENCES, journal, observe};
    use crate::services::SessionStore as _;
    let projects = Arc::new(MemoryProjects::default());
    let kept = Arc::new(crate::fakes::MemorySessions::default());
    let wt = Arc::new(MemoryWorktrees::default());
    wt.put(ROOT, "a.rs", "one\n");
    let build = |agent: &Arc<ScriptedAgent>| {
        Core::builder("test")
            .projects(projects.clone())
            .sessions(kept.clone())
            .agents(agent.clone())
            .worktrees(wt.clone())
            .worktrees_dir(PathBuf::from(WORKTREES))
            .build()
    };
    let before = build(&Arc::new(ScriptedAgent::new(say())));
    ok(
        &before,
        json!({"method": "projects.add", "params": {"root": ROOT}}),
    )
    .await;
    let mut rx = before.subscribe();
    let task = start_solo(&before, "claude").await;
    let worker = task.workers[0].clone();
    until(&mut rx, &worker.session.0, AgentStatus::Idle).await;
    wt.put(&worker.worktree, "a.rs", "one\ntwo\n");
    let items = reviews(&before).await;
    observe(&before, &task.id);
    let read = || kept.journal_read(&journal(&task.id), 0, 500).expect("read");
    let graph = replay(&read()).expect("readable");
    assert_eq!(graph.nodes[&worker.session.0].state, NodeState::Review);
    assert_eq!(graph.lead, None);
    assert!(!graph.working());
    drop(before);

    let after = build(&Arc::new(ScriptedAgent::new(say())));
    let written = read().len();
    let approve = approval(&after, &items[0].id.0, json!(null)).await;
    ok(&after, approve).await;
    observe(&after, &task.id);
    let entries = read();
    let graph = replay(&entries).expect("readable");
    assert_eq!(graph.nodes[&worker.session.0].state, NodeState::Kept);
    assert!(entries.len() > written, "the journal went on: {entries:?}");
    assert_eq!(
        kept.journal_read(DIFFERENCES, 0, 10).expect("read"),
        [],
        "the graph agrees with today's rule"
    );
}

/// The branch the list says `task`'s one worker is on.
async fn branch_of(core: &Core) -> String {
    let listed = ok(
        core,
        json!({"method": "orchestration.list", "params": {"project": "p1"}}),
    )
    .await;
    let Response::Orchestration(OrchestrationResponse::List(tasks)) = listed else {
        panic!("unexpected {listed:?}");
    };
    tasks[0].workers[0].branch.clone()
}

#[tokio::test]
async fn the_placeholder_branch_takes_the_tasks_first_name_once() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let task = start_solo(&f.core, "claude").await;
    let worker = task.workers[0].clone();
    until(&mut rx, &worker.session.0, AgentStatus::Idle).await;
    let rename = |title: &str| json!({"method": "agents.rename", "params": {"session": worker.session.0, "title": title}});
    ok(&f.core, rename("Fix the export button")).await;
    wait::settle().await;
    let named = format!("ovra/{}/fix-the-export-button", task.id.0);
    assert_eq!(branch_of(&f.core).await, named);
    let renamed = f.wt.renamed.lock().map(|r| r.clone()).unwrap_or_default();
    assert_eq!(
        renamed,
        [(
            PathBuf::from(&worker.worktree),
            format!("ovra/{}/agent", task.id.0),
            named.clone()
        )]
    );
    // Once: a later name leaves the branch as it is.
    ok(&f.core, rename("Something else")).await;
    wait::settle().await;
    assert_eq!(branch_of(&f.core).await, named);
}

#[tokio::test]
async fn a_pushed_placeholder_branch_keeps_its_name() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let task = start_solo(&f.core, "claude").await;
    let worker = task.workers[0].clone();
    until(&mut rx, &worker.session.0, AgentStatus::Idle).await;
    if let Ok(mut pushed) = f.wt.pushed.lock() {
        pushed.push(worker.branch.clone());
    }
    let rename = json!({"method": "agents.rename", "params": {
        "session": worker.session.0, "title": "Fix the export button"}});
    ok(&f.core, rename).await;
    wait::settle().await;
    assert_eq!(branch_of(&f.core).await, worker.branch);
}
