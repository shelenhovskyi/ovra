//! A task's access level is shared by each of its sessions.

use super::*;
use crate::protocol::policy::AccessLevel;

async fn levels(core: &Core) -> Vec<(String, Option<AccessLevel>)> {
    let list = json!({"method": "agents.list", "params": {"project": "p1"}});
    match ok(core, list).await {
        Response::Agents(AgentsResponse::List(list)) => {
            list.into_iter().map(|s| (s.id.0, s.access)).collect()
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn a_tasks_level_shows_on_its_coordinator_and_its_workers() {
    let f = fx(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work", "access": "edit_files"}});
    ok(&f.core, start).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, "w", "x", false).await;
    assert!(worker.is_ok());
    let edit = Some(AccessLevel::EditFiles);
    assert_eq!(
        levels(&f.core).await,
        [("s1".to_owned(), edit), ("s2".to_owned(), edit)]
    );
}

#[tokio::test]
async fn a_solo_tasks_level_shows_on_its_worker_and_none_takes_the_projects() {
    let f = fx(say()).await;
    let solo = |access: Option<&str>| {
        let mut start = json!({"method": "orchestration.start", "params": {
            "project": "p1", "prompt": "fix the typo", "solo": true}});
        if let Some(access) = access {
            start["params"]["access"] = json!(access);
        }
        start
    };
    ok(&f.core, solo(Some("work_alone"))).await;
    ok(&f.core, solo(None)).await;
    assert_eq!(
        levels(&f.core).await,
        [
            ("s1".to_owned(), Some(AccessLevel::WorkAlone)),
            ("s2".to_owned(), Some(AccessLevel::EditFiles))
        ]
    );
}

#[tokio::test]
async fn a_level_set_on_a_part_holds_for_the_whole_task() {
    let f = fx(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work", "access": "ask_first"}});
    ok(&f.core, start).await;
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(f.core.spawn_agent(&boss, "w", "x", false).await.is_ok());
    let set = json!({"method": "agents.set_access", "params": {
        "session": "s2", "level": "work_alone"}});
    ok(&f.core, set).await;
    let alone = Some(AccessLevel::WorkAlone);
    assert_eq!(
        levels(&f.core).await,
        [("s1".to_owned(), alone), ("s2".to_owned(), alone)]
    );
    // A part started later takes the task's level as it is now.
    assert!(f.core.spawn_agent(&boss, "v", "y", false).await.is_ok());
    assert_eq!(levels(&f.core).await[2], ("s3".to_owned(), alone));
}

/// The project's new tasks at full access, as the person sets it.
async fn new_tasks_full_access(core: &Core) {
    let set = json!({"method": "policy.set", "params": {"project": "p1", "policy": {
        "rules": [], "quiet": true, "ask_commands": true, "unsandboxed": true,
        "new_tasks": "full_access"}}});
    ok(core, set).await;
}

#[tokio::test]
async fn a_coordinator_job_and_every_part_it_starts_take_the_projects_full_access() {
    let f = fx(say()).await;
    new_tasks_full_access(&f.core).await;
    // From the Coordinator conversation: the job starts without a level.
    if let Ok(mut error) = f.agent.answer_error.lock() {
        *error = Some("no answer".into());
    }
    let mut events = f.core.subscribe();
    let send = json!({"method": "coordinator.send", "params": {
        "project": "p1", "text": "triage the feedback"}});
    ok(&f.core, send).await;
    while levels(&f.core).await.is_empty() {
        let _ = Core::next_event(&mut events).await;
    }
    let boss = caller("s1", ToolRole::Coordinator);
    for name in ["a", "b"] {
        assert!(f.core.spawn_agent(&boss, name, "x", false).await.is_ok());
    }
    let full = Some(AccessLevel::FullAccess);
    assert_eq!(
        levels(&f.core).await,
        [
            ("s1".to_owned(), full),
            ("s2".to_owned(), full),
            ("s3".to_owned(), full)
        ]
    );
    // A part decides at full access: a command runs without asking.
    let part = crate::agents::AgentHost::new(
        sid("s2"),
        ProjectId("p1".into()),
        f.core.inner_sessions(),
        f.core.sink(),
    );
    for command in [
        "npm test",
        // Owner, 2026-12-04: a part's script edit, a temporary folder and
        // the person's own tools in `~/.claude/bin`.
        "python3 -I - <<'EOF'\np='App/Buy.swift'\ns=open(p).read()\nopen(p,'w').write(s.replace('a','b'))\nEOF",
        "cd /tmp && ~/.claude/bin/redmine raw /issues/1.json > /tmp/i1.json",
    ] {
        let call = crate::fakes::tool("Bash", json!({"command": command}));
        assert_eq!(
            part.ask(call, None, None).await.decision,
            crate::protocol::permissions::Decision::Allow,
            "{command}"
        );
    }
}

#[tokio::test]
async fn a_job_started_before_full_access_keeps_its_level_until_the_person_raises_it() {
    let f = fx(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work"}});
    ok(&f.core, start).await;
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(f.core.spawn_agent(&boss, "w", "x", false).await.is_ok());
    // Looser new tasks never reach a running job (ADR 0019).
    new_tasks_full_access(&f.core).await;
    assert!(f.core.spawn_agent(&boss, "v", "y", false).await.is_ok());
    let edit = Some(AccessLevel::EditFiles);
    assert!(levels(&f.core).await.iter().all(|(_, l)| *l == edit));
    // Raised from a part's own approval ("Change access…"), the whole job has it.
    let set = json!({"method": "agents.set_access", "params": {
        "session": "s3", "level": "full_access"}});
    ok(&f.core, set).await;
    let full = Some(AccessLevel::FullAccess);
    assert!(levels(&f.core).await.iter().all(|(_, l)| *l == full));
}

#[tokio::test]
async fn a_coordinator_at_full_access_reads_its_parts_copies_in_ovras_data_unasked() {
    let agent = Arc::new(ScriptedAgent::new(say()));
    let wt = Arc::new(MemoryWorktrees::default());
    wt.put(ROOT, "a.rs", "one\n");
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(Arc::new(MemoryFs::default()))
        .agents(agent)
        .worktrees(wt)
        .worktrees_dir(PathBuf::from(WORKTREES))
        .data_dir(PathBuf::from(crate::test_path!("/data")))
        .build();
    ok(
        &core,
        json!({"method": "projects.add", "params": {"root": ROOT}}),
    )
    .await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work", "access": "full_access"}});
    ok(&core, start).await;
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(core.spawn_agent(&boss, "w", "x", false).await.is_ok());
    let copies = crate::orchestration::led_copies(&core, &sid("s1"));
    let [copy] = copies.as_slice() else {
        panic!("one part's copy: {copies:?}");
    };
    assert!(copy.starts_with(WORKTREES));
    let lead = crate::agents::AgentHost::new(
        sid("s1"),
        ProjectId("p1".into()),
        core.inner_sessions(),
        core.sink(),
    );
    let file = copy.join("package.json").to_string_lossy().into_owned();
    let read = crate::fakes::tool("Read", json!({"file_path": file}));
    assert_eq!(
        lead.ask(read, None, None).await.decision,
        crate::protocol::permissions::Decision::Allow
    );
    // The part's copy is no one else's: its worker has none to lead, nor
    // has another task's coordinator.
    assert!(crate::orchestration::led_copies(&core, &sid("s2")).is_empty());
    let other = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "other work", "access": "full_access"}});
    ok(&core, other).await;
    let boss = caller("s3", ToolRole::Coordinator);
    assert!(core.spawn_agent(&boss, "v", "y", false).await.is_ok());
    let theirs = crate::orchestration::led_copies(&core, &sid("s3"));
    assert_eq!(theirs.len(), 1);
    assert!(!theirs.contains(copy));
    assert_eq!(crate::orchestration::led_copies(&core, &sid("s1")), copies);
}

/// Each session's grants, in start order.
async fn grants_of(core: &Core) -> Vec<(String, usize)> {
    let mut all: Vec<_> = core
        .inner_sessions()
        .list(&crate::protocol::projects::ProjectId("p1".into()))
        .into_iter()
        .map(|info| (info.id.0, info.grants.len()))
        .collect();
    all.sort();
    all
}

#[tokio::test]
async fn a_grant_on_a_part_holds_for_the_whole_task_and_later_parts() {
    let f = fx_in_sandbox(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work"}});
    ok(&f.core, start).await;
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(f.core.spawn_agent(&boss, "w", "x", false).await.is_ok());
    let grant = json!({"method": "agents.grant", "params": {
        "session": "s2", "path": crate::test_path!("/opt/sdk")}});
    ok(&f.core, grant).await;
    assert_eq!(
        grants_of(&f.core).await,
        [("s1".to_owned(), 1), ("s2".to_owned(), 1)]
    );
    // A part started later takes the task's grants as they are now.
    assert!(f.core.spawn_agent(&boss, "v", "y", false).await.is_ok());
    assert_eq!(grants_of(&f.core).await[2], ("s3".to_owned(), 1));
}
