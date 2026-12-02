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
    for dir in [PathBuf::from(ROOT), copy(1), copy(2), own("t1")] {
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
    Fx { core, wt, fs, dev }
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
        Response::Orchestration(OrchestrationResponse::Task(task)) => task,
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
    loop {
        let now = ready(core).await;
        if now.state == want {
            return now;
        }
        tokio::task::yield_now().await;
    }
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
    for path in [
        ".ovra/setup.sh",
        ".worktreeinclude",
        "package.json",
        "web/package.json",
        "pnpm-lock.yaml",
        "Cargo.lock",
        "requirements-dev.txt",
        "rust-toolchain.toml",
    ] {
        assert!(super::shapes_setup(path), "{path}");
    }
    for path in ["src/main.rs", "README.md", "docs/package.md", "locks/x.rs"] {
        assert!(!super::shapes_setup(path), "{path}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_heavy_setup_keeps_no_copy_until_the_person_turns_it_on_and_off_removes_it() {
    let f = fx().await;
    solo(&f.core).await;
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
    assert!(removed.iter().any(|(dir, _)| dir == &copy(1)));

    // Back on; this setup takes six minutes, so by default it is off now.
    f.dev.hold_setup.store(true, Ordering::SeqCst);
    ok(
        &f.core,
        json!({"method": "orchestration.set_ready", "params": {"project": "p1", "on": true}}),
    )
    .await;
    while f.dev.setups.lock().map(|s| s.len()).unwrap_or_default() < 3 {
        tokio::task::yield_now().await;
    }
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
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    let none = ready(&f.core).await;
    assert_eq!((none.needed, none.state), (false, ReadyState::None));
    assert_eq!(f.dev.setups.lock().map(|s| s.len()).unwrap_or_default(), 1);
}
