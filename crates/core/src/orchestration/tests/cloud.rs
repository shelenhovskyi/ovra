//! Parts in Claude's cloud (ADR 0035, `docs/specs/cloud-parts.md`).

use super::*;
use std::time::Duration;

use crate::fakes::MemoryForge;

const SCRATCH: &str = crate::test_path!("/scratch");

async fn cloud_fx(forge: Arc<MemoryForge>) -> Fx {
    let f = fx_built(ScriptedAgent::new(say()), None, None, Some(forge)).await;
    ok(
        &f.core,
        json!({"method": "team.set_cloud", "params": {"project": "p1", "on": true}}),
    )
    .await;
    ok(
        &f.core,
        json!({"method": "team.save_template", "params": {"project": "p1", "place": "personal",
            "template": {"name": "far", "agent": "claude_cloud", "instructions": "Tests first."}}}),
    )
    .await;
    ok(
        &f.core,
        json!({"method": "team.set_steps", "params": {"project": "p1", "steps": {"parts": "far"}}}),
    )
    .await;
    f
}

/// Waits (in paused time) until `done` holds, at most an hour.
async fn until_true(mut done: impl FnMut() -> bool) {
    for _ in 0..3600 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    panic!("never happened");
}

fn status(f: &Fx, session: &SessionId) -> AgentStatus {
    f.core
        .sessions()
        .find(session, |s| s.status().clone())
        .unwrap_or_else(|e| panic!("{e}"))
}

#[tokio::test(start_paused = true)]
async fn a_cloud_part_pushes_its_base_and_brings_back_what_its_session_pushed() {
    let forge = Arc::new(MemoryForge::default());
    // Another session's branch, there before the part started.
    forge.branches.lock().expect("lock").insert(
        ("origin".into(), "claude/other-aaaaaa".into()),
        "old".into(),
    );
    let f = cloud_fx(forge.clone()).await;
    start_task(&f.core, 3).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f
        .core
        .spawn_agent(&boss, "w", "add b", false)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    until_true(|| !f.agent.cloud_starts.lock().expect("lock").is_empty()).await;

    // Its base went to GitHub on its own branch, before the session started.
    let pushed = forge.pushed.lock().expect("lock").clone();
    assert_eq!(pushed.len(), 1);
    assert_eq!(
        (pushed[0].0.as_str(), pushed[0].2.as_str()),
        ("origin", "ovra/t1/w")
    );
    let start = f.agent.cloud_starts.lock().expect("lock")[0].clone();
    assert_eq!(start.cwd, PathBuf::from(&worker.worktree));
    assert!(start.prompt.contains("add b") && start.prompt.contains("Tests first."));
    assert!(start.prompt.contains("Ovra-Part: done"));
    // Nothing ran here.
    assert_eq!(
        f.agent.started.lock().expect("lock").len(),
        1,
        "only the lead"
    );
    assert_eq!(status(&f, &worker.session), AgentStatus::Working);

    // The session pushes its own branch, which names it in its commit.
    f.wt.put(SCRATCH, "a.rs", "one\n");
    f.wt.put(SCRATCH, "b.rs", "new\n");
    f.wt.put(SCRATCH, ".claude/settings.json", "{\"hooks\": {}}\n");
    let head = f
        .core
        .worktrees()
        .snapshot(PathBuf::from(SCRATCH))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    forge.messages.lock().expect("lock").insert(
        head.clone(),
        "Add b\n\nClaude-Session: https://claude.ai/code/session_cloud1\nOvra-Part: done".into(),
    );
    forge
        .branches
        .lock()
        .expect("lock")
        .insert(("origin".into(), "claude/add-b-x1y2z3".into()), head);
    until_true(|| status(&f, &worker.session) == AgentStatus::Idle).await;
    assert_eq!(
        f.wt.files(&worker.worktree).get("b.rs").map(String::as_str),
        Some("new\n")
    );
    // Agent settings never come in from the cloud.
    assert!(
        !f.wt
            .files(&worker.worktree)
            .contains_key(".claude/settings.json")
    );

    // Messages reach the session; Stop tells it to wrap up.
    ok(
        &f.core,
        json!({"method": "agents.send", "params": {"session": worker.session, "text": "also c"}}),
    )
    .await;
    until_true(|| !f.agent.cloud_sends.lock().expect("lock").is_empty()).await;
    ok(
        &f.core,
        json!({"method": "agents.stop", "params": {"session": worker.session}}),
    )
    .await;
    until_true(|| f.agent.cloud_sends.lock().expect("lock").len() == 2).await;
    let sends = f.agent.cloud_sends.lock().expect("lock").clone();
    assert!(sends.iter().all(|s| s.id == "session_cloud1"));
    assert!(sends[0].text.contains("also c"));
    assert!(sends[1].text.starts_with("Stop now"));
}

#[tokio::test(start_paused = true)]
async fn a_cloud_session_that_cannot_start_fails_the_part() {
    let forge = Arc::new(MemoryForge::default());
    let f = cloud_fx(forge).await;
    *f.agent.cloud_error.lock().expect("lock") = Some("not signed in to claude.ai".into());
    start_task(&f.core, 3).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f
        .core
        .spawn_agent(&boss, "w", "add b", false)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    until_true(|| matches!(status(&f, &worker.session), AgentStatus::Failed { .. })).await;
    assert_eq!(
        status(&f, &worker.session),
        AgentStatus::Failed {
            message: "not signed in to claude.ai".into()
        }
    );
}

#[tokio::test(start_paused = true)]
async fn one_agent_alone_never_runs_in_the_cloud() {
    let forge = Arc::new(MemoryForge::default());
    let f = cloud_fx(forge.clone()).await;
    let refused = call(
        &f.core,
        json!({"method": "orchestration.start", "params": {
            "project": "p1", "prompt": "fix it", "agent": "claude_cloud", "solo": true}}),
    )
    .await
    .expect_err("refused");
    assert_eq!(refused.code, ErrorCode::BadRequest);
    assert!(forge.pushed.lock().expect("lock").is_empty());
    assert!(f.agent.cloud_starts.lock().expect("lock").is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_part_does_not_leave_once_origin_is_off_github() {
    let forge = Arc::new(MemoryForge::default());
    let f = cloud_fx(forge.clone()).await;
    // The switch is on, but origin moved after the person turned it on.
    forge.gh.lock().expect("lock").host = Some("gitlab.com".into());
    start_task(&f.core, 3).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f
        .core
        .spawn_agent(&boss, "w", "add b", false)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    until_true(|| matches!(status(&f, &worker.session), AgentStatus::Failed { .. })).await;
    assert!(forge.pushed.lock().expect("lock").is_empty());
    assert!(f.agent.cloud_starts.lock().expect("lock").is_empty());
}

#[test]
fn a_commit_names_its_session_and_says_how_the_part_ends() {
    use crate::orchestration::cloud::{Said, of_session, said};
    let id = "session_01Abc";
    let done =
        "Add the parser\n\nClaude-Session: https://claude.ai/code/session_01Abc\nOvra-Part: done\n";
    assert!(of_session(done, id));
    assert!(!of_session(done, "session_01Abd"));
    assert!(!of_session(
        "Claude-Session: https://example.com/code/session_01Abc",
        id
    ));
    assert_eq!(said(done), Said::Done);
    let asked = "Stuck on the schema\n\nShould dates be UTC?\n\nCo-Authored-By: Claude <x@y>\nOvra-Part: question";
    assert_eq!(said(asked), Said::Question("Should dates be UTC?".into()));
    assert_eq!(
        said("Only a title\nOvra-Part: question"),
        Said::Question("Only a title".into())
    );
    assert_eq!(said("Work in progress"), Said::Working);
    assert_eq!(said("x\nOvra-Part: maybe"), Said::Working);
}
