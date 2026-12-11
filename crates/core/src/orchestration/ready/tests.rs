use crate::fakes::wait;
use crate::protocol::projects::ProjectId;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::json;

use crate::Core;
use crate::fakes::{
    FakeDevServers, MemoryFs, MemoryProjects, MemoryWorktrees, ScriptedAgent, Step,
};
use crate::protocol::orchestration::{OrchestrationResponse, ReadyCopy, ReadyState, Task};
use crate::protocol::{Request, Response};
use crate::services::SetupEnd;

const ROOT: &str = crate::test_path!("/work/a");
const WORKTREES: &str = crate::test_path!("/data/worktrees");
const SETUP: &str = r#"{"setup": [{"command": ["pnpm", "install"]}]}"#;

struct Fx {
    core: Core,
    wt: Arc<MemoryWorktrees>,
    fs: Arc<MemoryFs>,
    dev: Arc<FakeDevServers>,
}

/// A project whose copies run one setup step, read from the main checkout,
/// the copies made ahead and the first task's own copy.
async fn fx() -> Fx {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("on it")]]));
    let wt = Arc::new(MemoryWorktrees::default());
    wt.put(ROOT, "a.rs", "one\n");
    let fs = Arc::new(MemoryFs::default());
    for dir in [PathBuf::from(ROOT), copy(1), copy(2), copy(3), own("t1")] {
        fs.put(&dir, ".ovra/worktree.json", SETUP);
    }
    let dev = Arc::new(FakeDevServers::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(fs.clone())
        .agents(agent)
        .worktrees(wt.clone())
        .worktrees_dir(PathBuf::from(WORKTREES))
        .dev_servers(dev.clone())
        .build();
    ok(
        &core,
        json!({"method": "projects.add", "params": {"root": ROOT}}),
    )
    .await;
    allow(&core, Path::new(ROOT), SETUP).await;
    Fx { core, wt, fs, dev }
}

/// The person allowed the steps `text` as they read in `dir`.
async fn allow(core: &Core, dir: &Path, text: &str) {
    let steps = super::super::setup::parse(text).unwrap_or_else(|e| panic!("{e}"));
    let fingerprint = super::super::prepare::setup_fingerprint(core, dir, text, &steps).await;
    let fingerprint = fingerprint.unwrap_or_else(|| panic!("unreadable in {}", dir.display()));
    super::allow(core, &ProjectId("p1".into()), fingerprint);
}

fn copy(n: u32) -> PathBuf {
    Path::new(WORKTREES)
        .join("p1")
        .join("ready")
        .join(n.to_string())
}

fn own(task: &str) -> PathBuf {
    Path::new(WORKTREES).join("p1").join(task).join("agent")
}

async fn ok(core: &Core, json: serde_json::Value) -> Response {
    let request: Request = serde_json::from_value(json).unwrap_or_else(|e| panic!("{e}"));
    core.handle(request).await.unwrap_or_else(|e| panic!("{e}"))
}

async fn solo(core: &Core) -> Task {
    let started = ok(
        core,
        json!({"method": "orchestration.start", "params": {
            "project": "p1", "prompt": "do it", "solo": true}}),
    )
    .await;
    match started {
        Response::Orchestration(OrchestrationResponse::Task(task)) => *task,
        other => panic!("unexpected {other:?}"),
    }
}

async fn ready(core: &Core) -> ReadyCopy {
    match ok(
        core,
        json!({"method": "orchestration.ready", "params": {"project": "p1"}}),
    )
    .await
    {
        Response::Orchestration(OrchestrationResponse::Ready(ready)) => ready,
        other => panic!("unexpected {other:?}"),
    }
}

/// Waits until the copy made ahead is in `want`.
async fn until(core: &Core, want: ReadyState) -> ReadyCopy {
    wait::until_some_async(&format!("the copy ahead {want:?}"), async || {
        let now = ready(core).await;
        (now.state == want).then_some(now)
    })
    .await
}

/// The `OVRA_PORT` of the setup in `dir`.
fn port(f: &Fx, dir: &Path) -> Option<String> {
    let setups = f.dev.setups.lock().map(|s| s.clone()).unwrap_or_default();
    let (_, steps) = setups.iter().find(|(pod, _)| pod.work_dir == dir)?;
    let env = steps[0].line.env.clone();
    env.into_iter()
        .find(|(k, _)| k == "OVRA_PORT")
        .and_then(|(_, v)| v)
        .map(|v| v.to_string_lossy().into_owned())
}

#[tokio::test]
async fn the_next_task_takes_the_copy_made_ahead_set_up_and_moved_to_the_project_now() {
    let f = fx().await;
    // Nothing is made ahead before a task shows that copies are used.
    let none = ready(&f.core).await;
    assert_eq!(
        (none.needed, none.on, none.state),
        (true, true, ReadyState::None)
    );

    let first = solo(&f.core).await;
    assert_eq!(first.workers[0].worktree, own("t1").to_string_lossy());
    let made = until(&f.core, ReadyState::Ready).await;
    assert!(made.disk.is_some());
    let setups = f.dev.setups.lock().map(|s| s.clone()).unwrap_or_default();
    assert_eq!(setups.len(), 2);
    let found = setups.iter().find(|(pod, _)| pod.work_dir == copy(1));
    let Some((pod, _)) = found else {
        panic!("no setup in the copy made ahead");
    };
    // Set up in a worker's sandbox (with the repository's history), on
    // ports of its own.
    assert_eq!(pod.profile.read, vec![Path::new(ROOT).join(".git")]);
    assert_eq!(port(&f, &copy(1)).as_deref(), Some("41010"));
    assert_eq!(pod.profile.work_env.as_ref().map(|e| e.port), Some(41010));

    // The person changes a file; the next task starts from that.
    f.wt.put(ROOT, "a.rs", "two\n");
    let second = solo(&f.core).await;
    let worker = &second.workers[0];
    assert_eq!(worker.worktree, copy(1).to_string_lossy());
    assert_eq!(worker.branch, "ovra/t2/agent");
    assert_eq!(worker.setup, None);
    assert_eq!(
        f.wt.files(copy(1)).get("a.rs").map(String::as_str),
        Some("two\n")
    );
    let reused = f.wt.reused.lock().map(|r| r.clone()).unwrap_or_default();
    assert_eq!(reused.len(), 1);
    assert_eq!(
        (&reused[0].0, reused[0].1.as_str()),
        (&copy(1), "ovra/t2/agent")
    );
    let locked = f.wt.locked.lock().map(|l| l.clone()).unwrap_or_default();
    assert_eq!(
        locked.get(&copy(1)).map(String::as_str),
        Some("Ovra: t2/agent")
    );
    // Its ports went with it, and the next copy is made behind it.
    let prep = f.core.orchestration_state().lock().tasks[1].prep[0].port;
    assert_eq!(prep, 41010);
    until(&f.core, ReadyState::Ready).await;
    assert_eq!(f.dev.setups.lock().map(|s| s.len()).unwrap_or_default(), 3);
    assert_eq!(port(&f, &copy(2)).as_deref(), Some("41020"));
    let state = f.core.orchestration_state().lock();
    assert_eq!(
        super::dir(&state, &crate::protocol::projects::ProjectId("p1".into())),
        Some(copy(2))
    );
}

#[tokio::test]
async fn a_changed_lock_file_makes_the_task_set_up_its_own_copy() {
    let f = fx().await;
    solo(&f.core).await;
    until(&f.core, ReadyState::Ready).await;
    f.fs.put(&own("t2"), ".ovra/worktree.json", SETUP);
    f.wt.put(ROOT, "pnpm-lock.yaml", "lock: 2\n");

    let second = solo(&f.core).await;
    assert_eq!(second.workers[0].worktree, own("t2").to_string_lossy());
    let removed = f.wt.removed.lock().map(|r| r.clone()).unwrap_or_default();
    assert!(removed.iter().any(|(dir, _)| dir == &copy(1)));
    let deleted =
        f.wt.deleted_branches
            .lock()
            .map(|d| d.clone())
            .unwrap_or_default();
    assert!(
        deleted
            .iter()
            .any(|(_, branch, _)| branch == "ovra/ready/1")
    );
    // It took the copy's ports, which are free again.
    let state = f.core.orchestration_state().lock();
    assert_eq!(state.tasks[1].prep[0].port, 41010);
}

#[test]
fn what_the_setup_reads_is_told_apart() {
    let named = ["scripts/bootstrap.sh".to_owned()];
    for path in [
        ".ovra/setup.sh",
        ".worktreeinclude",
        "web/.gitignore",
        "package.json",
        "web/package.json",
        "pnpm-lock.yaml",
        "pnpm-workspace.yaml",
        "bun.lockb",
        "Cargo.lock",
        ".cargo/config.toml",
        "requirements-dev.txt",
        "rust-toolchain.toml",
        "build.gradle.kts",
        "scripts/bootstrap.sh",
    ] {
        assert!(super::shapes_setup(path, &named), "{path}");
    }
    for path in [
        "src/main.rs",
        "README.md",
        "docs/package.md",
        "locks/x.rs",
        "scripts/x.sh",
    ] {
        assert!(!super::shapes_setup(path, &named), "{path}");
    }
}

#[tokio::test]
async fn a_copy_that_cannot_be_moved_leaves_the_task_its_own() {
    let f = fx().await;
    solo(&f.core).await;
    until(&f.core, ReadyState::Ready).await;
    f.fs.put(&own("t2"), ".ovra/worktree.json", SETUP);
    *f.wt.refuse_reuse.lock().unwrap_or_else(|e| e.into_inner()) = Some("in the way".into());
    let second = solo(&f.core).await;
    assert_eq!(second.workers[0].worktree, own("t2").to_string_lossy());
    let removed = f.wt.removed.lock().map(|r| r.clone()).unwrap_or_default();
    assert!(removed.iter().any(|(dir, _)| dir == &copy(1)));
}

#[tokio::test]
async fn a_copy_made_ahead_is_no_leftover() {
    let f = fx().await;
    solo(&f.core).await;
    until(&f.core, ReadyState::Ready).await;
    let left = ok(
        &f.core,
        json!({"method": "orchestration.leftovers", "params": {"project": "p1"}}),
    )
    .await;
    assert_eq!(
        left,
        Response::Orchestration(OrchestrationResponse::Leftovers(Vec::new()))
    );
}

#[tokio::test]
async fn a_failed_setup_leaves_no_copy() {
    let f = fx().await;
    let ended = SetupEnd::Failed {
        step: 0,
        code: Some(1),
        reason: None,
    };
    *f.dev.setup_end.lock().unwrap_or_else(|e| e.into_inner()) = Some(ended);
    ok(
        &f.core,
        json!({"method": "orchestration.set_ready", "params": {"project": "p1", "on": true}}),
    )
    .await;
    wait::until("a copy removed", || {
        !f.wt.removed.lock().map(|r| r.is_empty()).unwrap_or(true)
    })
    .await;
    let none = until(&f.core, ReadyState::None).await;
    assert!(none.on);
    let removed = f.wt.removed.lock().map(|r| r.clone()).unwrap_or_default();
    assert_eq!(removed[0].0, copy(1));
}

/// The copy made ahead runs its own steps only as allowed: one whose
/// steps differ from the allowed ones in the project runs nothing and goes.
#[tokio::test]
async fn a_copy_made_ahead_with_other_steps_runs_nothing() {
    let f = fx().await;
    f.fs.put(
        &copy(1),
        ".ovra/worktree.json",
        &SETUP.replace("pnpm", "npm"),
    );
    ok(
        &f.core,
        json!({"method": "orchestration.set_ready", "params": {"project": "p1", "on": true}}),
    )
    .await;
    wait::until("a copy removed", || {
        !f.wt.removed.lock().map(|r| r.is_empty()).unwrap_or(true)
    })
    .await;
    assert_eq!(f.dev.setups.lock().map(|s| s.len()).unwrap_or_default(), 0);
    let removed = f.wt.removed.lock().map(|r| r.clone()).unwrap_or_default();
    assert_eq!(removed[0].0, copy(1));
}

#[tokio::test(start_paused = true)]
async fn a_heavy_setup_keeps_no_copy_until_the_person_turns_it_on_and_off_removes_it() {
    let f = fx().await;
    // By default a setup of six minutes keeps no copy.
    f.dev.hold_setup.store(true, Ordering::SeqCst);
    let core = f.core.clone();
    let first = tokio::spawn(async move { solo(&core).await });
    wait::until("two setup runs", || {
        f.dev.setups.lock().map(|s| s.len()).unwrap_or_default() >= 2
    })
    .await;
    tokio::time::advance(Duration::from_secs(6 * 60)).await;
    f.dev.finish_setup();
    f.dev.finish_setup();
    assert!(first.await.is_ok());
    wait::until("a copy removed", || {
        !f.wt.removed.lock().map(|r| r.is_empty()).unwrap_or(true)
    })
    .await;
    let off = until(&f.core, ReadyState::None).await;
    assert!(!off.on);
    f.dev.hold_setup.store(false, Ordering::SeqCst);
    ok(
        &f.core,
        json!({"method": "orchestration.set_ready", "params": {"project": "p1", "on": true}}),
    )
    .await;
    until(&f.core, ReadyState::Ready).await;
    // Off removes it at once.
    let off = ok(
        &f.core,
        json!({"method": "orchestration.set_ready", "params": {"project": "p1", "on": false}}),
    )
    .await;
    let Response::Orchestration(OrchestrationResponse::Ready(off)) = off else {
        panic!("unexpected {off:?}");
    };
    assert_eq!((off.on, off.state), (false, ReadyState::None));
    let removed = f.wt.removed.lock().map(|r| r.clone()).unwrap_or_default();
    assert!(removed.iter().any(|(dir, _)| dir == &copy(2)));

    // Back on; this setup takes six minutes too.
    f.dev.hold_setup.store(true, Ordering::SeqCst);
    ok(
        &f.core,
        json!({"method": "orchestration.set_ready", "params": {"project": "p1", "on": true}}),
    )
    .await;
    wait::until("four setup runs", || {
        f.dev.setups.lock().map(|s| s.len()).unwrap_or_default() >= 4
    })
    .await;
    tokio::time::advance(Duration::from_secs(6 * 60)).await;
    f.dev.finish_setup();
    // The person said on: it stays, heavy or not.
    let kept = until(&f.core, ReadyState::Ready).await;
    assert!(kept.on);
    let state = f.core.orchestration_state().lock();
    let heavy = state
        .ready
        .values()
        .all(|r| r.heavy && r.choice == Some(true));
    assert!(heavy);
}

#[tokio::test]
async fn a_project_without_setup_steps_gets_no_copy_ahead() {
    let f = fx().await;
    f.fs.put(Path::new(ROOT), ".ovra/worktree.json", "{}");
    solo(&f.core).await;
    wait::settle().await;
    let none = ready(&f.core).await;
    assert_eq!((none.needed, none.state), (false, ReadyState::None));
    assert_eq!(f.dev.setups.lock().map(|s| s.len()).unwrap_or_default(), 1);
}

/// Steps the person never allowed make no copy ahead: none would run
/// (item G4, 2026-12-11).
#[tokio::test]
async fn steps_never_allowed_get_no_copy_ahead() {
    let f = fx().await;
    f.fs.put(
        Path::new(ROOT),
        ".ovra/worktree.json",
        &SETUP.replace("pnpm", "npm"),
    );
    solo(&f.core).await;
    wait::settle().await;
    let none = ready(&f.core).await;
    assert_eq!(none.state, ReadyState::None);
    // Only the task's own copy, whose steps the person allowed, set up.
    assert_eq!(f.dev.setups.lock().map(|s| s.len()).unwrap_or_default(), 1);
}

#[tokio::test]
async fn a_copy_left_half_made_or_half_taken_goes_after_a_restart() {
    let f = fx().await;
    solo(&f.core).await;
    until(&f.core, ReadyState::Ready).await;
    {
        let state = f.core.orchestration_state();
        let mut guard = state.lock();
        for ready in guard.ready.values_mut() {
            if let Some(copy) = ready.copy.as_mut() {
                copy.taken = Some("t9/agent".into());
            }
        }
        super::restore(&f.core, &mut guard);
        assert!(guard.ready.values().all(|r| r.copy.is_none()));
    }
    wait::until("a copy removed", || {
        !f.wt.removed.lock().map(|r| r.is_empty()).unwrap_or(true)
    })
    .await;
    let removed = f.wt.removed.lock().map(|r| r.clone()).unwrap_or_default();
    assert_eq!(removed[0].0, copy(1));
}

#[tokio::test]
async fn a_copy_a_worker_holds_stays_after_a_restart() {
    let f = fx().await;
    solo(&f.core).await;
    until(&f.core, ReadyState::Ready).await;
    {
        let state = f.core.orchestration_state();
        let mut guard = state.lock();
        // Ovra stopped after the worker took the folder, before it settled.
        for ready in guard.ready.values_mut() {
            if let Some(copy) = ready.copy.as_mut() {
                copy.taken = Some("t1/agent".into());
            }
        }
        guard.tasks[0].workers[0].worktree = copy(1).to_string_lossy().into_owned();
        super::restore(&f.core, &mut guard);
        assert!(guard.ready.values().all(|r| r.copy.is_none()));
    }
    wait::settle().await;
    let removed = f.wt.removed.lock().map(|r| r.clone()).unwrap_or_default();
    assert!(
        removed.iter().all(|(dir, _)| dir != &copy(1)),
        "{removed:?}"
    );
}

#[tokio::test]
async fn steps_are_suggested_from_lockfiles_and_use_writes_them() {
    let fs = Arc::new(MemoryFs::default());
    fs.put(Path::new(ROOT), "package-lock.json", "{}");
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(fs.clone())
        .worktrees(Arc::new(MemoryWorktrees::default()))
        .worktrees_dir(PathBuf::from(WORKTREES))
        .build();
    ok(
        &core,
        json!({"method": "projects.add", "params": {"root": ROOT}}),
    )
    .await;
    let before = ready(&core).await;
    assert!(!before.needed);
    let npm = ["npm", "ci", "--prefer-offline", "--no-audit", "--no-fund"];
    assert_eq!(before.suggested, [npm.map(str::to_owned).to_vec()]);

    let used = ok(
        &core,
        json!({"method": "orchestration.use_setup", "params": {"project": "p1"}}),
    )
    .await;
    let Response::Orchestration(OrchestrationResponse::Ready(after)) = used else {
        panic!("unexpected {used:?}");
    };
    assert!(after.needed);
    assert!(after.suggested.is_empty());
    // The person pressed Use on these steps: they run without asking.
    let used = super::super::prepare::gate(&core, &ProjectId("p1".into()), Path::new(ROOT)).await;
    assert!(matches!(used, super::super::prepare::Gate::Steps(s) if !s.is_empty()));
    let request: Request = serde_json::from_value(
        json!({"method": "orchestration.use_setup", "params": {"project": "p1"}}),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    // The person's file now stands: nothing is written over it.
    assert!(core.handle(request).await.is_err());

    // A broken file of the person's gets no suggestion.
    fs.put(Path::new(ROOT), ".ovra/worktree.json", "not json");
    let broken = ready(&core).await;
    assert!(!broken.needed && broken.suggested.is_empty());
}
