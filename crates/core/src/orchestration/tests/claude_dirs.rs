//! The folders the person's Claude settings add to a project
//! (`permissions.additionalDirectories`, `docs/specs/claude-folders.md`):
//! every session of the project gets them, the Coordinator's and a task's
//! in its own copy alike, through the wall between groups.

use super::*;
use crate::services::ProjectStore;

const DESK: &str = crate::test_path!("/home/me/desk");
const OTHER: &str = crate::test_path!("/home/me/other");

/// A core with `p1` at [`ROOT`], alone in a group, whose local Claude
/// settings add [`DESK`] (a project behind the wall) and two folders Ovra
/// keeps out; `trusted` when the person trusts its settings.
async fn fx_desk(trusted: bool) -> (Core, Arc<ScriptedAgent>) {
    let agent = Arc::new(ScriptedAgent::new(say()));
    let fs = Arc::new(MemoryFs::default());
    let wt = Arc::new(MemoryWorktrees::default());
    wt.put(ROOT, "a.rs", "one\n");
    let projects = Arc::new(MemoryProjects::default());
    let core = Core::builder("test")
        .projects(projects.clone())
        .fs(fs.clone())
        .agents(agent.clone())
        .worktrees(wt)
        .worktrees_dir(PathBuf::from(WORKTREES))
        .build();
    for root in [ROOT, DESK, OTHER] {
        ok(
            &core,
            json!({"method": "projects.add", "params": {"root": root}}),
        )
        .await;
    }
    ok(
        &core,
        json!({"method": "projects.group", "params": {"name": "flow", "projects": ["p1"]}}),
    )
    .await;
    let settings = json!({"permissions": {"additionalDirectories": [
        format!("{DESK}/"), "/etc/x/y", ".", 7
    ]}});
    fs.put(
        std::path::Path::new(ROOT),
        ".claude/settings.local.json",
        &settings.to_string(),
    );
    if trusted {
        let config = agent.config.lock().map(|c| c.clone());
        let config = config.unwrap_or_else(|e| panic!("{e}"));
        let set = projects.set_trusted(&ProjectId("p1".into()), Some(config));
        assert!(set.is_ok());
    }
    (core, agent)
}

/// The spec of the Coordinator's answer to a message.
async fn coordinator_answer(core: &Core, agent: &ScriptedAgent) -> Vec<AgentSpec> {
    ok(
        core,
        json!({"method": "coordinator.send", "params": {"project": "p1", "text": "Where is Desk?"}}),
    )
    .await;
    crate::fakes::wait::until_some("the Coordinator's answer", || {
        let asked = agent
            .answered_once
            .lock()
            .map(|a| a.clone())
            .unwrap_or_default();
        (!asked.is_empty()).then_some(asked)
    })
    .await
}

fn walled_names(walled: &[PathBuf]) -> Vec<PathBuf> {
    let mut walled = walled.to_vec();
    walled.sort();
    walled
}

#[tokio::test]
async fn the_coordinator_and_a_task_in_its_copy_work_in_the_folder_claude_adds() {
    let (core, agent) = fx_desk(true).await;
    let desk = PathBuf::from(DESK);
    let asked = coordinator_answer(&core, &agent).await;
    // The Coordinator reads it as it reads the project: no task elsewhere.
    let coordinator = &asked[0];
    assert_eq!(coordinator.add_dirs, std::slice::from_ref(&desk));
    assert!(coordinator.sandbox.read.contains(&desk));
    assert_eq!(walled_names(&coordinator.walled), [PathBuf::from(OTHER)]);

    // A task in its own copy, where the local settings file is not: Ovra
    // adds the folder itself, and decides there as the person's "Read and
    // write" folder.
    let mut rx = core.subscribe();
    let task = match ok(
        &core,
        json!({"method": "orchestration.start", "params": {
            "project": "p1", "prompt": "teach Desk the new field", "agent": "claude", "solo": true}}),
    )
    .await
    {
        Response::Orchestration(OrchestrationResponse::Task(task)) => *task,
        other => panic!("unexpected {other:?}"),
    };
    let worker = &task.workers[0];
    until(&mut rx, &worker.session.0, AgentStatus::Idle).await;
    let started = agent.started.lock().map(|s| s.clone()).unwrap_or_default();
    let spec = &started[0];
    assert_eq!(spec.cwd, PathBuf::from(&worker.worktree));
    assert_eq!(spec.add_dirs, std::slice::from_ref(&desk));
    assert!(spec.sandbox.read.contains(&desk));
    assert_eq!(walled_names(&spec.walled), [PathBuf::from(OTHER)]);
    let dirs = core.sessions().find(&worker.session, |s| s.claude_dirs());
    assert_eq!(
        dirs.ok(),
        Some(vec![crate::agents::claude_dirs::Added {
            dir: desk,
            by_project: true
        }])
    );
}

#[tokio::test]
async fn a_project_s_settings_add_nothing_until_the_person_trusts_them() {
    let (core, agent) = fx_desk(false).await;
    let asked = coordinator_answer(&core, &agent).await;
    assert!(asked[0].add_dirs.is_empty());
    assert_eq!(
        walled_names(&asked[0].walled),
        [PathBuf::from(DESK), PathBuf::from(OTHER)]
    );
}
