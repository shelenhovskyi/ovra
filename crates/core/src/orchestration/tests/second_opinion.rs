//! A second opinion: a research session that reads a review item's own
//! folder (`docs/specs/second-opinion.md`).

use super::*;
use crate::protocol::agents::{AgentKind, Capabilities, ProviderInfo};

fn gemini() -> ProviderInfo {
    ProviderInfo {
        id: AgentKind::Gemini,
        name: "Gemini".into(),
        terminal: None,
        capabilities: Capabilities {
            approvals: true,
            ..Capabilities::default()
        },
    }
}

/// A core whose only agent is Gemini, playing `turns` in every session.
async fn gemini_core(turns: Vec<Vec<Step>>) -> (Core, Arc<ScriptedAgent>, Arc<MemoryWorktrees>) {
    let agent = Arc::new(ScriptedAgent::new(turns).as_provider(gemini()));
    let wt = Arc::new(MemoryWorktrees::default());
    wt.put(ROOT, "a.rs", "one\n");
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .worktrees(wt.clone())
        .worktrees_dir(PathBuf::from(WORKTREES))
        .build();
    ok(
        &core,
        json!({"method": "projects.add", "params": {"root": ROOT}}),
    )
    .await;
    (core, agent, wt)
}

fn opinion(agent: &str, mode: &str, review: &str) -> serde_json::Value {
    json!({"method": "agents.start", "params": {
        "project": "p1", "agent": agent, "mode": mode, "prompt": "Find problems",
        "no_web": mode == "research", "review": review}})
}

/// A worker's item with a changed file, and the worker's worktree.
async fn worker_item(core: &Core, wt: &MemoryWorktrees) -> (ReviewItem, String) {
    let task = match ok(
        core,
        json!({"method": "orchestration.start", "params": {
            "project": "p1", "prompt": "fix the typo", "agent": "gemini", "solo": true}}),
    )
    .await
    {
        Response::Orchestration(OrchestrationResponse::Task(task)) => task,
        other => panic!("unexpected {other:?}"),
    };
    let worktree = task.workers[0].worktree.clone();
    wt.put(&worktree, "a.rs", "one\ntwo\n");
    let items = reviews(core).await;
    (items[0].clone(), worktree)
}

#[tokio::test]
async fn a_second_opinion_reads_the_workers_copy_read_only() {
    let (core, agent, wt) = gemini_core(say()).await;
    let (item, worktree) = worker_item(&core, &wt).await;
    ok(&core, opinion("gemini", "research", &item.id.0)).await;
    let started = agent.started.lock().map(|s| s.clone()).unwrap_or_default();
    let [_, reviewer] = started.as_slice() else {
        panic!("a worker and a reviewer: {started:?}");
    };
    assert_eq!(reviewer.mode, SessionMode::Research);
    assert_eq!(reviewer.cwd, PathBuf::from(&worktree));
    assert!(reviewer.no_web);
    assert_eq!(reviewer.tools, None);
    assert_eq!(reviewer.sandbox.work_dir, PathBuf::from(&worktree));
    assert!(reviewer.sandbox.work_dir_read_only);
    // The worktree's history lives in the main repository's git folder.
    assert_eq!(reviewer.sandbox.read, [PathBuf::from(ROOT).join(".git")]);
    // It makes no review item of its own.
    assert_eq!(reviews(&core).await.len(), 1);
}

#[tokio::test]
async fn gemini_reads_only_a_workers_open_item() {
    let (core, _, wt) = gemini_core(say()).await;
    // Without an item it would read the main checkout.
    let plain = json!({"method": "agents.start", "params": {
        "project": "p1", "agent": "gemini", "mode": "research", "prompt": "x"}});
    assert_eq!(code(call(&core, plain).await), ErrorCode::Unavailable);
    let (item, _) = worker_item(&core, &wt).await;
    // Only research reads an item.
    let direct = opinion("gemini", "direct", &item.id.0);
    assert_eq!(code(call(&core, direct).await), ErrorCode::BadRequest);
    let unknown = opinion("gemini", "research", "r99");
    assert_eq!(code(call(&core, unknown).await), ErrorCode::NotFound);
    let mut elsewhere = opinion("gemini", "research", &item.id.0);
    elsewhere["params"]["project"] = json!("p2");
    assert!(call(&core, elsewhere).await.is_err());
    // A decided item has nothing left to read.
    ok(&core, approval(&core, &item.id.0, json!(null)).await).await;
    let decided = opinion("gemini", "research", &item.id.0);
    assert_eq!(code(call(&core, decided).await), ErrorCode::Conflict);
}

#[tokio::test]
async fn a_person_s_own_item_is_read_by_claude_only() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let direct = json!({"method": "agents.start", "params": {
        "project": "p1", "agent": "claude", "mode": "direct", "prompt": "fix it"}});
    ok(&f.core, direct).await;
    until(&mut rx, "s1", AgentStatus::Idle).await;
    f.wt.put(ROOT, "a.rs", "one\ntwo\n");
    let items = reviews(&f.core).await;
    ok(&f.core, opinion("claude", "research", &items[0].id.0)).await;
    let started = f
        .agent
        .started
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
    let reviewer = &started[1];
    assert_eq!(reviewer.cwd, PathBuf::from(ROOT));
    assert!(reviewer.sandbox.work_dir_read_only);
    assert!(reviewer.sandbox.read.is_empty());
}

#[tokio::test]
async fn a_reading_acp_agent_may_read_but_not_run_edit_or_call_servers() {
    let steps = vec![vec![
        Step::Use {
            tool: "acp:read",
            input: json!({"paths": ["a.rs"]}),
        },
        // Without the web: a search that names no place is refused.
        Step::Use {
            tool: "acp:search",
            input: json!({"query": "rust loops"}),
        },
        Step::Use {
            tool: "acp:execute",
            input: json!({"command": "cargo test"}),
        },
        Step::Use {
            tool: "acp:edit",
            input: json!({}),
        },
        Step::Use {
            tool: "acp:other",
            input: json!({}),
        },
        Step::Say("Two problems."),
    ]];
    let (core, _, wt) = gemini_core(steps).await;
    let (item, _) = worker_item(&core, &wt).await;
    let mut rx = core.subscribe();
    let reviewer = match ok(&core, opinion("gemini", "research", &item.id.0)).await {
        Response::Agents(AgentsResponse::Session(info)) => info.id,
        other => panic!("unexpected {other:?}"),
    };
    until(&mut rx, &reviewer.0, AgentStatus::Idle).await;
    let results: Vec<bool> = transcript(&core, &reviewer.0)
        .await
        .into_iter()
        .filter_map(|m| match m {
            AgentMessage::ToolResult { is_error, .. } => Some(is_error),
            _ => None,
        })
        .collect();
    // Its read needs nobody; the rest is refused without asking.
    assert_eq!(results, [false, true, true, true, true]);
}

#[tokio::test]
async fn a_reading_acp_agent_is_never_resumed() {
    let (core, agent, wt) = gemini_core(say()).await;
    let (item, _) = worker_item(&core, &wt).await;
    let mut rx = core.subscribe();
    let reviewer = match ok(&core, opinion("gemini", "research", &item.id.0)).await {
        Response::Agents(AgentsResponse::Session(info)) => info.id,
        other => panic!("unexpected {other:?}"),
    };
    until(&mut rx, &reviewer.0, AgentStatus::Idle).await;
    ok(
        &core,
        json!({"method": "agents.stop", "params": {"session": reviewer.0}}),
    )
    .await;
    until(&mut rx, &reviewer.0, AgentStatus::Stopped).await;
    let resume =
        json!({"method": "agents.resume", "params": {"session": reviewer.0, "prompt": "again"}});
    let refused = call(&core, resume).await.expect_err("refused");
    assert!(refused.message.contains("own copy"), "{}", refused.message);
    let started = agent.started.lock().map(|s| s.len()).unwrap_or(0);
    assert_eq!(started, 2, "a worker and one reviewer, never resumed");
}
