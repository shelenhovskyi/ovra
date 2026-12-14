//! The project's check before review (`docs/specs/review-check.md`).

use crate::fakes::wait;
use std::sync::atomic::Ordering;

use super::*;
use crate::fakes::FakeDevServers;
use crate::protocol::audit::{AuditEvent, AuditLogEvent};
use crate::protocol::review::{ReviewCheck, ReviewCheckState};
use crate::services::SetupEnd;

struct Checked {
    core: Core,
    dev: Arc<FakeDevServers>,
    fs: Arc<MemoryFs>,
    wt: Arc<MemoryWorktrees>,
}

/// A core with project `p1` and fake pods; `check` is the text of
/// `.ovra/check.json` in the main checkout, if any.
async fn checked(check: Option<&str>) -> Checked {
    checked_with(check, ScriptedAgent::new(say())).await
}

async fn checked_with(check: Option<&str>, agent: ScriptedAgent) -> Checked {
    checked_on(check, agent, FakeDevServers::default()).await
}

async fn checked_on(check: Option<&str>, agent: ScriptedAgent, dev: FakeDevServers) -> Checked {
    let wt = Arc::new(MemoryWorktrees::default());
    let fs = Arc::new(MemoryFs::default());
    let dev = Arc::new(dev);
    wt.put(ROOT, "a.rs", "one\n");
    if let Some(text) = check {
        fs.put(std::path::Path::new(ROOT), ".ovra/check.json", text);
    }
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(fs.clone())
        .agents(Arc::new(agent))
        .worktrees(wt.clone())
        .worktrees_dir(PathBuf::from(WORKTREES))
        .dev_servers(dev.clone())
        .audit(Arc::new(crate::fakes::MemoryAudit::default()))
        .build();
    ok(
        &core,
        json!({"method": "projects.add", "params": {"root": ROOT}}),
    )
    .await;
    set_auto_keep(&core, false).await;
    Checked { core, dev, fs, wt }
}

/// Starts a task with one worker, `s2`, that changed a file and is idle.
async fn worker(f: &Checked, rx: &mut broadcast::Receiver<Event>) -> ToolCaller {
    let (me, copy) = idle_worker(f, rx).await;
    f.wt.put(&copy, "a.rs", "two\n");
    me
}

/// Starts a task with one worker, `s2`, idle with no changes yet; its copy.
async fn idle_worker(f: &Checked, rx: &mut broadcast::Receiver<Event>) -> (ToolCaller, String) {
    start_task(&f.core, 3).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, "w", "x", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(rx, "s2", AgentStatus::Idle).await;
    (caller("s2", ToolRole::Worker), worker.worktree)
}

async fn check(core: &Core) -> Option<ReviewCheck> {
    reviews(core)
        .await
        .into_iter()
        .next()
        .and_then(|i| i.check.map(|c| *c))
}

/// Waits until the item's check is no longer running.
async fn settled(core: &Core, rx: &mut broadcast::Receiver<Event>) -> Option<ReviewCheck> {
    loop {
        let now = check(core).await;
        if now
            .as_ref()
            .is_none_or(|c| c.state != ReviewCheckState::Running)
        {
            return now;
        }
        match Core::next_event(rx).await {
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
}

async fn log(core: &Core) -> Result<Vec<String>, ProtocolError> {
    let request = json!({"method": "review.check_log", "params": {"id": "r1"}});
    match call(core, request).await? {
        Response::Review(ReviewResponse::CheckLog { lines }) => Ok(lines),
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn a_workers_review_runs_the_check_in_its_worktrees_pod() {
    let f = checked(Some(r#"{"command": ["just", "check"], "timeout": 900}"#)).await;
    let mut rx = f.core.subscribe();
    let me = worker(&f, &mut rx).await;
    f.dev.hold_setup.store(true, Ordering::SeqCst);
    *f.dev.setup_output.lock().unwrap_or_else(|e| e.into_inner()) =
        vec!["ok 12 tests".into(), "\u{1b}[32mdone\u{1b}[0m".into()];
    assert!(f.core.request_review(&me, None, "done").await.is_ok());

    let running = check(&f.core).await.map(|c| (c.state, c.command));
    assert_eq!(
        running,
        Some((ReviewCheckState::Running, "just check".to_owned()))
    );
    // It runs in the background: the pod gets it soon after.
    let setups = || f.dev.setups.lock().map(|s| s.clone()).unwrap_or_default();
    wait::until("the pod's run", || !setups().is_empty()).await;
    let setups = setups();
    let [(pod, steps)] = setups.as_slice() else {
        panic!("{setups:?}");
    };
    let worktree = pod.work_dir.clone();
    assert!(worktree.starts_with(WORKTREES), "{worktree:?}");
    let line = &steps[0].line;
    assert_eq!(
        (line.program.clone(), line.args.clone(), line.cwd.clone()),
        ("just".into(), vec!["check".into()], worktree)
    );
    assert_eq!(steps[0].timeout.as_secs(), 900);

    f.dev.finish_setup();
    let done = settled(&f.core, &mut rx).await.map(|c| (c.state, c.detail));
    assert_eq!(done, Some((ReviewCheckState::Passed, None)));
    assert_eq!(
        log(&f.core).await.ok(),
        Some(vec!["ok 12 tests".into(), "\u{1b}[32mdone\u{1b}[0m".into()])
    );
}

/// Without a sandbox, where pods may run without one, the check runs
/// there: the person defined it in the main checkout, where agents cannot
/// write (`docs/specs/auto-level.md`, default 2).
#[tokio::test]
async fn without_a_sandbox_the_check_runs_where_pods_may() {
    let mut dev = FakeDevServers::default();
    dev.no_sandbox = true;
    let f = checked_on(
        Some(r#"{"command": ["just", "check"]}"#),
        ScriptedAgent::new(say()),
        dev,
    )
    .await;
    let mut rx = f.core.subscribe();
    let me = worker(&f, &mut rx).await;
    let mut audit = f.core.subscribe();
    assert!(f.core.request_review(&me, None, "done").await.is_ok());
    // Below Auto the person sees the command first: nothing ran.
    let asks = settled(&f.core, &mut rx)
        .await
        .map(|c| (c.state, c.command));
    assert_eq!(
        asks,
        Some((ReviewCheckState::Asks, "just check".to_owned()))
    );
    assert_eq!(f.dev.setups.lock().map(|s| s.len()).unwrap_or(1), 0);
    for other in [
        "just  check",
        "just check --fix",
        "just\u{202e} check",
        "just\u{61c} check",
    ] {
        let run = json!({"method": "review.run_check", "params": {"id": "r1", "command": other}});
        assert!(call(&f.core, run).await.is_err(), "{other}");
    }
    let run =
        json!({"method": "review.run_check", "params": {"id": "r1", "command": "just check"}});
    ok(&f.core, run).await;
    let done = passes(&f, &mut rx, 1).await.map(|c| c.state);
    assert_eq!(done, Some(ReviewCheckState::Passed));
    // Let once, it runs by itself from then on.
    let again = json!({"method": "review.run_check", "params": {"id": "r1"}});
    ok(&f.core, again).await;
    let done = passes(&f, &mut rx, 2).await.map(|c| c.state);
    assert_eq!(done, Some(ReviewCheckState::Passed));
    let setups = f.dev.setups.lock().map(|s| s.clone()).unwrap_or_default();
    assert!(
        matches!(&setups[..], [(a, _), (b, _)] if a.unsandboxed && b.unsandboxed),
        "{setups:?}"
    );
    // A changed command asks again, and nothing runs.
    f.fs.put(
        std::path::Path::new(ROOT),
        ".ovra/check.json",
        r#"{"command": ["just", "test"]}"#,
    );
    let changed = json!({"method": "review.run_check", "params": {"id": "r1"}});
    ok(&f.core, changed).await;
    let asks = settled(&f.core, &mut rx)
        .await
        .map(|c| (c.state, c.command));
    assert_eq!(asks, Some((ReviewCheckState::Asks, "just test".to_owned())));
    assert_eq!(f.dev.setups.lock().map(|s| s.len()).unwrap_or_default(), 2);
    // Activity shows what ran.
    let ran = async {
        loop {
            match audit.recv().await {
                Ok(Event::Audit(AuditLogEvent::Appended(entry))) => {
                    if let AuditEvent::CheckRan { command } = entry.event {
                        return Some(command);
                    }
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => return None,
            }
        }
    };
    let ran = tokio::time::timeout(std::time::Duration::from_secs(2), ran).await;
    assert_eq!(ran.ok().flatten().as_deref(), Some("just check"));
}

#[tokio::test]
async fn without_a_sandbox_a_task_at_auto_runs_the_check_unasked() {
    let mut dev = FakeDevServers::default();
    dev.no_sandbox = true;
    let f = checked_on(
        Some(r#"{"command": ["just", "check"]}"#),
        ScriptedAgent::new(say()),
        dev,
    )
    .await;
    let mut rx = f.core.subscribe();
    let me = worker(&f, &mut rx).await;
    let set = json!({"method": "agents.set_access", "params": {"session": "s2", "level": "auto"}});
    ok(&f.core, set).await;
    assert!(f.core.request_review(&me, None, "done").await.is_ok());
    let done = passes(&f, &mut rx, 1).await.map(|c| c.state);
    assert_eq!(done, Some(ReviewCheckState::Passed));
}

#[tokio::test]
async fn a_failed_or_slow_check_says_why() {
    for (end, want) in [
        (
            SetupEnd::Failed {
                step: 0,
                code: Some(2),
                reason: None,
            },
            "exit code 2",
        ),
        (SetupEnd::TimedOut { step: 0 }, "timed out after 600 s"),
        (
            SetupEnd::Failed {
                step: 0,
                code: None,
                reason: Some("no such program: just".into()),
            },
            "could not start: no such program: just",
        ),
    ] {
        let f = checked(Some(r#"{"command": ["just", "check"]}"#)).await;
        let mut rx = f.core.subscribe();
        let me = worker(&f, &mut rx).await;
        *f.dev.setup_end.lock().unwrap_or_else(|e| e.into_inner()) = Some(end);
        assert!(f.core.request_review(&me, None, "done").await.is_ok());
        let done = settled(&f.core, &mut rx).await;
        let done = done.map(|c| (c.state, c.detail.unwrap_or_default()));
        assert_eq!(done, Some((ReviewCheckState::Failed, want.to_owned())));
    }
}

#[tokio::test(start_paused = true)]
async fn a_check_far_slower_than_usual_says_so_and_a_passed_one_counts() {
    let f = checked(Some(r#"{"command": ["just", "check"]}"#)).await;
    let mut rx = f.core.subscribe();
    let me = worker(&f, &mut rx).await;
    // Three earlier runs took 10 s each.
    {
        let state = f.core.orchestration_state();
        let mut guard = state.lock();
        let project = guard.reviews.first().map(|r| r.project.clone());
        let project = project.unwrap_or_else(|| ProjectId("p1".into()));
        let times = guard.check_times.entry(project).or_default();
        for _ in 0..3 {
            times.add(std::time::Duration::from_secs(10));
        }
    }
    f.dev.hold_setup.store(true, Ordering::SeqCst);
    assert!(f.core.request_review(&me, None, "done").await.is_ok());
    wait::until("the pod's run", || {
        !f.dev.setups.lock().map(|s| s.is_empty()).unwrap_or(true)
    })
    .await;
    tokio::time::advance(std::time::Duration::from_secs(60)).await;
    f.dev.finish_setup();
    let done = settled(&f.core, &mut rx).await;
    let slow = done
        .and_then(|c| c.slow)
        .map(|s| (s.took_secs >= 60, s.usual_secs));
    assert_eq!(slow, Some((true, 10)));
    // The passed run is one of the times now, and they are saved.
    let state = f.core.orchestration_state();
    let kept: usize = state.lock().check_times.values().map(|t| t.len()).sum();
    assert_eq!(kept, 4);
}

#[tokio::test]
async fn without_a_check_nothing_runs_and_a_broken_one_says_what_is_wrong() {
    let f = checked(None).await;
    let mut rx = f.core.subscribe();
    let me = worker(&f, &mut rx).await;
    assert!(f.core.request_review(&me, None, "done").await.is_ok());
    assert_eq!(check(&f.core).await, None);
    assert_eq!(code(log(&f.core).await), ErrorCode::NotFound);

    // The file broke since: the item says so, and nothing runs.
    let root = std::path::Path::new(ROOT);
    f.fs.put(
        root,
        ".ovra/check.json",
        r#"{"command": ["x"], "shell": true}"#,
    );
    assert!(f.core.request_review(&me, None, "again").await.is_ok());
    let broken = check(&f.core).await.map(|c| (c.state, c.detail));
    assert_eq!(
        broken,
        Some((
            ReviewCheckState::Failed,
            Some("the check file is broken".into())
        ))
    );
    let why = log(&f.core).await.unwrap_or_default().join("\n");
    assert!(why.contains("unknown field `shell`"), "{why}");
    assert!(f.dev.setups.lock().map(|s| s.is_empty()).unwrap_or(false));
}

#[tokio::test]
async fn the_check_goes_once_the_worker_works_again() {
    let f = checked(Some(r#"{"command": ["just", "check"]}"#)).await;
    let mut rx = f.core.subscribe();
    let me = worker(&f, &mut rx).await;
    f.dev.hold_setup.store(true, Ordering::SeqCst);
    assert!(f.core.request_review(&me, None, "done").await.is_ok());
    let running = check(&f.core).await.map(|c| c.state);
    assert_eq!(running, Some(ReviewCheckState::Running));

    // A message wakes it: the files the check judged are gone, and the
    // running command with them.
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(
        f.core
            .send_message(&boss, &sid("s2"), "one more thing")
            .await
            .is_ok()
    );
    until(&mut rx, "s2", AgentStatus::Idle).await;
    assert_eq!(check(&f.core).await, None);
    // The finish of the killed run changes nothing.
    f.dev.finish_setup();
    assert_eq!(check(&f.core).await, None);
}

/// The runs the fake pod got.
fn setups(f: &Checked) -> usize {
    f.dev.setups.lock().map(|s| s.len()).unwrap_or(0)
}

#[tokio::test]
async fn a_new_request_replaces_the_running_check_and_a_stop_ends_it() {
    let f = checked(Some(r#"{"command": ["just", "check"]}"#)).await;
    let mut rx = f.core.subscribe();
    let me = worker(&f, &mut rx).await;
    f.dev.hold_setup.store(true, Ordering::SeqCst);
    assert!(f.core.request_review(&me, None, "done").await.is_ok());
    wait::until("the pod's run", || setups(&f) >= 1).await;
    assert_eq!(setups(&f), 1);
    assert!(
        f.core
            .request_review(&me, None, "done, really")
            .await
            .is_ok()
    );
    wait::until("the pod's second run", || setups(&f) >= 2).await;
    assert_eq!(setups(&f), 2);
    let running = check(&f.core).await.map(|c| c.state);
    assert_eq!(running, Some(ReviewCheckState::Running));

    // An unfinished check ends with its worker, and its end changes nothing.
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(f.core.stop_agent(&boss, &sid("s2")).is_ok());
    until(&mut rx, "s2", AgentStatus::Stopped).await;
    assert_eq!(check(&f.core).await, None);
    f.dev.finish_setup();
    assert_eq!(check(&f.core).await, None);
}

#[tokio::test]
async fn a_request_during_the_turn_runs_once_the_turn_ends() {
    let bash = Step::Use {
        tool: "Bash",
        input: json!({"command": "make"}),
    };
    let agent = ScriptedAgent::new(vec![vec![Step::Say("on it")], vec![bash]]);
    let f = checked_with(Some(r#"{"command": ["just", "check"]}"#), agent).await;
    let mut rx = f.core.subscribe();
    let me = worker(&f, &mut rx).await;
    // Its next turn waits for the person, mid-turn, when it asks for review.
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(
        f.core
            .send_message(&boss, &sid("s2"), "build it")
            .await
            .is_ok()
    );
    let asked = loop {
        match Core::next_event(&mut rx).await {
            Some(Event::Permissions(PermissionsEvent::Requested(r))) => break r.id.clone(),
            Some(_) => {}
            None => panic!("core closed"),
        }
    };
    assert!(f.core.request_review(&me, None, "done").await.is_ok());
    wait::settle().await;
    assert_eq!(setups(&f), 0, "not during the turn");
    let running = check(&f.core).await.map(|c| c.state);
    assert_eq!(running, Some(ReviewCheckState::Running));

    let answer =
        json!({"method": "permissions.answer", "params": {"id": asked, "decision": "allow"}});
    ok(&f.core, answer).await;
    until(&mut rx, "s2", AgentStatus::Idle).await;
    let done = settled(&f.core, &mut rx).await.map(|c| c.state);
    assert_eq!(done, Some(ReviewCheckState::Passed));
    wait::until("the pod's run", || setups(&f) >= 1).await;
    assert_eq!(setups(&f), 1);
}

/// A run asked for during a turn at Auto, without a sandbox, asks the
/// person once the turn ends when the task's level went below Auto meanwhile.
#[tokio::test]
async fn a_queued_check_asks_when_the_level_fell_below_auto_before_it_starts() {
    // Its second turn takes a while (of paused time), so the review asked
    // for during it is queued. Each run starts the script again.
    let agent = ScriptedAgent::new(vec![vec![Step::Say("on it")], vec![Step::Wait(60_000)]]);
    let mut dev = FakeDevServers::default();
    dev.no_sandbox = true;
    let f = checked_on(Some(r#"{"command": ["just", "check"]}"#), agent, dev).await;
    let mut rx = f.core.subscribe();
    // It changes its copy only in the turn that asks for review: a turn
    // that ends with changes and no request would get finish notes.
    let (me, copy) = idle_worker(&f, &mut rx).await;
    let auto = json!({"method": "agents.set_access", "params": {"session": "s2", "level": "auto"}});
    ok(&f.core, auto).await;
    tokio::time::pause();
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(
        f.core
            .send_message(&boss, &sid("s2"), "build it")
            .await
            .is_ok()
    );
    // Raised to Auto, the part starts again with the message
    // (`agents::relaunch`): its new run's first turn is short.
    until(&mut rx, "s2", AgentStatus::Stopped).await;
    until(&mut rx, "s2", AgentStatus::Idle).await;
    let more = f.core.send_message(&boss, &sid("s2"), "build more").await;
    assert!(more.is_ok(), "{more:?}");
    f.wt.put(&copy, "a.rs", "two\n");
    assert!(f.core.request_review(&me, None, "done").await.is_ok());
    let running = check(&f.core).await.map(|c| c.state);
    assert_eq!(running, Some(ReviewCheckState::Running), "queued at Auto");

    let lower =
        json!({"method": "agents.set_access", "params": {"session": "s2", "level": "edit_files"}});
    ok(&f.core, lower).await;
    until(&mut rx, "s2", AgentStatus::Idle).await;
    let asks = settled(&f.core, &mut rx)
        .await
        .map(|c| (c.state, c.command));
    assert_eq!(
        asks,
        Some((ReviewCheckState::Asks, "just check".to_owned()))
    );
    assert_eq!(f.dev.setups.lock().map(|s| s.len()).unwrap_or(1), 0);
}

/// Waits until `f`'s fake pod got `n` runs, then lets them finish.
async fn passes(f: &Checked, rx: &mut broadcast::Receiver<Event>, n: usize) -> Option<ReviewCheck> {
    let runs = || f.dev.setups.lock().map(|s| s.len()).unwrap_or(0);
    loop {
        if runs() >= n {
            break;
        }
        match Core::next_event(rx).await {
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
    settled(&f.core, rx).await
}

/// A solo task's agent, `s1`, idle after its first turn; its worktree.
async fn solo(f: &Checked, rx: &mut broadcast::Receiver<Event>) -> String {
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "fix it", "agent": "claude", "solo": true}});
    let Response::Orchestration(OrchestrationResponse::Task(task)) = ok(&f.core, start).await
    else {
        panic!("no task");
    };
    until(rx, "s1", AgentStatus::Idle).await;
    task.workers[0].worktree.clone()
}

async fn turn(core: &Core, rx: &mut broadcast::Receiver<Event>, text: &str) {
    let send = json!({"method": "agents.send", "params": {"session": "s1", "text": text}});
    ok(core, send).await;
    until(rx, "s1", AgentStatus::Working).await;
    until(rx, "s1", AgentStatus::Idle).await;
}

#[tokio::test]
async fn a_persons_own_agent_is_checked_when_a_turn_leaves_new_changes() {
    let f = checked(Some(r#"{"command": ["just", "check"]}"#)).await;
    let mut rx = f.core.subscribe();
    let worktree = solo(&f, &mut rx).await;
    // A turn without changes runs nothing.
    assert_eq!(check(&f.core).await, None);

    f.wt.put(&worktree, "a.rs", "two\n");
    turn(&f.core, &mut rx, "go on").await;
    let done = passes(&f, &mut rx, 1).await.map(|c| (c.state, c.stale));
    assert_eq!(done, Some((ReviewCheckState::Passed, false)));
    let pods = f.dev.setups.lock().map(|s| s.clone()).unwrap_or_default();
    assert_eq!(pods[0].0.work_dir, PathBuf::from(&worktree));

    // A turn that changes nothing keeps the result; the files it judged
    // are still there.
    turn(&f.core, &mut rx, "anything else?").await;
    let kept = check(&f.core).await.map(|c| (c.state, c.stale));
    assert_eq!(kept, Some((ReviewCheckState::Passed, false)));
    assert_eq!(f.dev.setups.lock().map(|s| s.len()).unwrap_or(0), 1);

    // Files changed outside a turn: the result is stale until it runs again.
    f.wt.put(&worktree, "a.rs", "three\n");
    let stale = check(&f.core).await.map(|c| (c.state, c.stale));
    assert_eq!(stale, Some((ReviewCheckState::Passed, true)));
    *f.dev.setup_end.lock().unwrap_or_else(|e| e.into_inner()) = Some(SetupEnd::Failed {
        step: 0,
        code: Some(1),
        reason: None,
    });
    ok(
        &f.core,
        json!({"method": "review.run_check", "params": {"id": "r1"}}),
    )
    .await;
    let again = passes(&f, &mut rx, 2).await.map(|c| (c.state, c.stale));
    assert_eq!(again, Some((ReviewCheckState::Failed, false)));
}

/// Runs a solo task's check once, ending with `end` and printing `output`,
/// then restarts the core on the same stores; the core after the restart.
async fn restarted_after(end: SetupEnd, output: &[&str]) -> Core {
    let projects = Arc::new(MemoryProjects::default());
    let sessions = Arc::new(crate::fakes::MemorySessions::default());
    let wt = Arc::new(MemoryWorktrees::default());
    let fs = Arc::new(MemoryFs::default());
    let dev = Arc::new(FakeDevServers::default());
    wt.put(ROOT, "a.rs", "one\n");
    fs.put(
        std::path::Path::new(ROOT),
        ".ovra/check.json",
        r#"{"command": ["just", "check"]}"#,
    );
    let build = || {
        Core::builder("test")
            .projects(projects.clone())
            .sessions(sessions.clone())
            .fs(fs.clone())
            .agents(Arc::new(ScriptedAgent::new(say())))
            .worktrees(wt.clone())
            .worktrees_dir(PathBuf::from(WORKTREES))
            .dev_servers(dev.clone())
            .build()
    };
    let f = Checked {
        core: build(),
        dev: dev.clone(),
        fs: fs.clone(),
        wt: wt.clone(),
    };
    ok(
        &f.core,
        json!({"method": "projects.add", "params": {"root": ROOT}}),
    )
    .await;
    let mut rx = f.core.subscribe();
    let worktree = solo(&f, &mut rx).await;
    f.wt.put(&worktree, "a.rs", "two\n");
    *f.dev.setup_end.lock().unwrap_or_else(|e| e.into_inner()) = Some(end);
    *f.dev.setup_output.lock().unwrap_or_else(|e| e.into_inner()) =
        output.iter().map(|l| (*l).to_owned()).collect();
    turn(&f.core, &mut rx, "go on").await;
    assert!(passes(&f, &mut rx, 1).await.is_some());
    drop(f);
    build()
}

#[tokio::test]
async fn a_passed_check_is_kept_across_a_restart_without_its_log() {
    let after = restarted_after(SetupEnd::Done, &["ok 12 tests"]).await;
    let kept = check(&after).await.map(|c| (c.state, c.stale));
    assert_eq!(kept, Some((ReviewCheckState::Passed, false)));
    let lines = log(&after).await.unwrap_or_default();
    assert_eq!(
        lines,
        ["Ovra keeps a check's output only until it restarts."]
    );
}

#[tokio::test]
async fn a_failed_check_keeps_its_output_across_a_restart() {
    // Why it failed is what the person needs to read, whenever they look.
    let failed = SetupEnd::Failed {
        step: 0,
        code: Some(2),
        reason: None,
    };
    let output = [
        "running 3 tests",
        "test a::b ... FAILED",
        "make: *** [test] Error 2",
    ];
    let after = restarted_after(failed, &output).await;
    let kept = check(&after).await.map(|c| (c.state, c.detail));
    assert_eq!(
        kept,
        Some((ReviewCheckState::Failed, Some("exit code 2".to_owned())))
    );
    assert_eq!(log(&after).await.unwrap_or_default(), output);
}

#[tokio::test]
async fn a_direct_agent_is_checked_in_the_main_checkouts_pod() {
    let runtime = Arc::new(WithDirect {
        scripted: ScriptedAgent::new(say()),
        direct: std::sync::Mutex::new(None),
    });
    let wt = Arc::new(MemoryWorktrees::default());
    let fs = Arc::new(MemoryFs::default());
    let dev = Arc::new(FakeDevServers::default());
    wt.put(ROOT, "a.rs", "one\n");
    fs.put(
        std::path::Path::new(ROOT),
        ".ovra/check.json",
        r#"{"command": ["just", "check"]}"#,
    );
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(fs.clone())
        .agents(runtime.clone())
        .worktrees(wt.clone())
        .worktrees_dir(PathBuf::from(WORKTREES))
        .dev_servers(dev.clone())
        .build();
    ok(
        &core,
        json!({"method": "projects.add", "params": {"root": ROOT}}),
    )
    .await;
    let mut rx = core.subscribe();
    ok(
        &core,
        json!({"method": "agents.start", "params": {
            "project": "p1", "agent": "claude", "mode": "direct", "prompt": "go"}}),
    )
    .await;
    let fx = DirectFx {
        core: core.clone(),
        wt: wt.clone(),
        runtime: runtime.clone(),
        worktree: String::new(),
    };
    let host = runtime
        .direct
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
        .unwrap_or_else(|| panic!("no direct session"));
    host.status(AgentStatus::Working);
    fx.direct_writes("a.rs", "two\n").await;
    host.status(AgentStatus::Idle);
    let f = Checked { core, dev, fs, wt };
    let done = passes(&f, &mut rx, 1).await.map(|c| c.state);
    assert_eq!(done, Some(ReviewCheckState::Passed));
    let pods = f.dev.setups.lock().map(|s| s.clone()).unwrap_or_default();
    let (pod, steps) = &pods[0];
    assert_eq!(pod.work_dir, PathBuf::from(ROOT));
    assert_eq!(steps[0].line.cwd, PathBuf::from(ROOT));
    // The main checkout's own pod: a worker's would also read `<root>/.git`.
    assert!(pod.profile.read.is_empty(), "{:?}", pod.profile.read);
}

#[tokio::test]
async fn warnings_point_at_the_tests_an_agent_weakened() {
    let f = checked(None).await;
    let mut rx = f.core.subscribe();
    f.wt.put(
        ROOT,
        "src/a.test.ts",
        "it('adds', () => {\n  expect(add(1, 1)).toBe(2);\n});\n",
    );
    let worktree = solo(&f, &mut rx).await;
    f.wt.put(&worktree, "src/a.test.ts", "it.skip('adds', () => {\n});\n");
    f.wt.put(
        &worktree,
        "src/b.ts",
        "// eslint-disable-next-line\nexport const b = 1;\n",
    );
    let request = json!({"method": "review.warnings", "params": {"id": "r1"}});
    let Response::Review(ReviewResponse::Warnings { warnings }) = ok(&f.core, request).await else {
        panic!("no warnings");
    };
    let found: Vec<_> = warnings
        .iter()
        .map(|w| (w.kind, w.path.as_str(), w.line, w.old))
        .collect();
    use crate::protocol::review::ReviewWarningKind as K;
    assert_eq!(
        found,
        [
            (K::AssertionRemoved, "src/a.test.ts", Some(2), true),
            (K::TestSkipped, "src/a.test.ts", Some(1), false),
            (K::CheckSilenced, "src/b.ts", Some(1), false),
        ]
    );
}

#[tokio::test]
async fn a_coordinators_worker_is_checked_only_when_review_is_asked() {
    let f = checked(Some(r#"{"command": ["just", "check"]}"#)).await;
    let mut rx = f.core.subscribe();
    let _me = worker(&f, &mut rx).await;
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(
        f.core
            .send_message(&boss, &sid("s2"), "go on")
            .await
            .is_ok()
    );
    until(&mut rx, "s2", AgentStatus::Working).await;
    until(&mut rx, "s2", AgentStatus::Idle).await;
    // Ending a turn without asking runs no check (Ovra sends the part its
    // finish note, ADR 0042 decision 8); its own request does.
    crate::fakes::wait::until("the turn's end read", || {
        !crate::orchestration::parts::ending(&f.core, &sid("s2"))
    })
    .await;
    assert!(check(&f.core).await.is_none());
    let me = caller("s2", ToolRole::Worker);
    assert!(f.core.request_review(&me, None, "done").await.is_ok());
    while check(&f.core).await.is_none() {
        assert!(Core::next_event(&mut rx).await.is_some(), "core closed");
    }
}

#[tokio::test]
async fn run_again_works_for_an_ended_agent_and_not_for_a_decided_item() {
    let f = checked(Some(r#"{"command": ["just", "check"]}"#)).await;
    let mut rx = f.core.subscribe();
    let worktree = solo(&f, &mut rx).await;
    f.wt.put(&worktree, "a.rs", "two\n");
    let stop = json!({"method": "agents.stop", "params": {"session": "s1"}});
    ok(&f.core, stop).await;
    until(&mut rx, "s1", AgentStatus::Stopped).await;
    let run = json!({"method": "review.run_check", "params": {"id": "r1"}});
    ok(&f.core, run.clone()).await;
    let done = passes(&f, &mut rx, 1).await.map(|c| c.state);
    assert_eq!(done, Some(ReviewCheckState::Passed));

    let reject = json!({"method": "review.reject", "params": {"id": "r1"}});
    ok(&f.core, reject).await;
    assert_eq!(code(call(&f.core, run).await), ErrorCode::Conflict);
}

/// With "Keep changes: Automatically" (`docs/specs/auto-keep.md`) the keep
/// waits for the check: a pass keeps, a failure leaves it to the person.
#[tokio::test]
async fn ovras_keep_waits_for_the_check_and_only_a_pass_keeps() {
    for passes in [false, true] {
        let f = checked(Some(r#"{"command": ["just", "check"]}"#)).await;
        set_auto_keep(&f.core, true).await;
        let mut rx = f.core.subscribe();
        let me = worker(&f, &mut rx).await;
        f.dev.hold_setup.store(true, Ordering::SeqCst);
        if !passes {
            *f.dev.setup_end.lock().unwrap_or_else(|e| e.into_inner()) = Some(SetupEnd::Failed {
                step: 0,
                code: Some(1),
                reason: None,
            });
        }
        assert!(f.core.request_review(&me, None, "done").await.is_ok());
        crate::orchestration::auto_keep::run(&f.core, &sid("s2")).await;
        assert_eq!(
            reviews(&f.core).await[0].state,
            ReviewState::Open,
            "running"
        );

        f.dev.finish_setup();
        settled(&f.core, &mut rx).await;
        // The check's end looks again by itself; a failure keeps nothing.
        crate::orchestration::auto_keep::run(&f.core, &sid("s2")).await;
        let mut state = reviews(&f.core).await[0].state;
        while passes && state == ReviewState::Open {
            assert!(Core::next_event(&mut rx).await.is_some(), "core closed");
            state = reviews(&f.core).await[0].state;
        }
        let want = if passes {
            ReviewState::Approved
        } else {
            ReviewState::Open
        };
        assert_eq!(state, want, "passes: {passes}");
        let kept = f.wt.files(ROOT).get("a.rs").map(String::as_str) == Some("two\n");
        assert_eq!(kept, passes);
        // The coordinator hears that the check ran on what went in.
        let told = transcript(&f.core, "s1").await.into_iter().any(|m| {
            matches!(m, AgentMessage::UserText { text, .. }
                if text.contains("The project's check `just check` passed on these files."))
        });
        assert_eq!(told, passes);
        if !passes {
            let held = reviews(&f.core).await[0].held.clone();
            assert_eq!(held, Some(crate::protocol::review::Held::Check));
        }
    }
}

/// The sandbox's empty placeholders stand in a worker's copy while its
/// process or the check's runs there, and go when it ends: a pass judged
/// the same files either way, so it keeps and never reads as stale.
#[tokio::test]
async fn sandbox_placeholders_that_come_and_go_leave_a_pass_standing() {
    let f = checked(Some(r#"{"command": ["just", "check"]}"#)).await;
    let mut rx = f.core.subscribe();
    start_task(&f.core, 3).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let spawned = f.core.spawn_agent(&boss, "w", "x", false).await;
    let copy = spawned.unwrap_or_else(|e| panic!("{e}")).worktree;
    until(&mut rx, "s2", AgentStatus::Idle).await;
    let me = caller("s2", ToolRole::Worker);
    f.wt.put(&copy, "a.rs", "two\n");
    f.wt.put(&copy, "CLAUDE.md", "");
    f.wt.put(&copy, ".mcp.json", "");
    assert!(f.core.request_review(&me, None, "done").await.is_ok());
    let passed = settled(&f.core, &mut rx).await.map(|c| (c.state, c.stale));
    assert_eq!(passed, Some((ReviewCheckState::Passed, false)));
    // The worker's process ended: its placeholders went.
    f.wt.delete(&copy, "CLAUDE.md");
    f.wt.delete(&copy, ".mcp.json");
    let now = check(&f.core).await.map(|c| (c.state, c.stale));
    assert_eq!(now, Some((ReviewCheckState::Passed, false)));
    set_auto_keep(&f.core, true).await;
    crate::orchestration::auto_keep::run(&f.core, &sid("s2")).await;
    assert_eq!(reviews(&f.core).await[0].state, ReviewState::Approved);
}

/// A check that went before it finished (the agent worked again) passed
/// nothing: Ovra's keep waits for the person.
#[tokio::test]
async fn ovras_keep_waits_when_the_check_went_unfinished() {
    let f = checked(Some(r#"{"command": ["just", "check"]}"#)).await;
    set_auto_keep(&f.core, true).await;
    let mut rx = f.core.subscribe();
    let me = worker(&f, &mut rx).await;
    f.dev.hold_setup.store(true, Ordering::SeqCst);
    assert!(f.core.request_review(&me, None, "done").await.is_ok());
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(
        f.core
            .send_message(&boss, &sid("s2"), "go on")
            .await
            .is_ok()
    );
    until(&mut rx, "s2", AgentStatus::Working).await;
    until(&mut rx, "s2", AgentStatus::Idle).await;
    assert_eq!(check(&f.core).await, None, "the run went");
    crate::orchestration::auto_keep::run(&f.core, &sid("s2")).await;
    let item = reviews(&f.core).await.remove(0);
    // No run says nothing yet: a new one's end looks again.
    assert_eq!((item.state, item.held), (ReviewState::Open, None));
}

/// Without `.ovra/check.json` Ovra runs the project's own tests it finds;
/// only a real failure holds its keep, a runner that is missing does not.
#[tokio::test]
async fn ovra_finds_the_projects_tests_and_only_their_failure_holds_its_keep() {
    let killed = SetupEnd::Failed {
        step: 0,
        code: None,
        reason: None,
    };
    let code1 = SetupEnd::Failed {
        step: 0,
        code: Some(1),
        reason: None,
    };
    for (end, log, state, kept) in [
        (
            code1.clone(),
            "1 failed, 3 passed in 0.10s",
            ReviewCheckState::Failed,
            false,
        ),
        // Killed (a crash, out of memory), its pod gone, or timed out: failed.
        (killed, "", ReviewCheckState::Failed, false),
        (
            SetupEnd::Failed {
                step: 0,
                code: None,
                reason: Some("the pod ended".into()),
            },
            "",
            ReviewCheckState::Failed,
            false,
        ),
        (
            SetupEnd::TimedOut { step: 0 },
            "",
            ReviewCheckState::Failed,
            false,
        ),
        (
            code1.clone(),
            "/usr/bin/python3: No module named pytest",
            ReviewCheckState::NotRun,
            true,
        ),
    ] {
        let f = checked(None).await;
        f.fs.put(
            std::path::Path::new(ROOT),
            "test_a.py",
            "def test_a():\n    assert True\n",
        );
        set_auto_keep(&f.core, true).await;
        let mut rx = f.core.subscribe();
        let me = worker(&f, &mut rx).await;
        *f.dev.setup_output.lock().unwrap_or_else(|e| e.into_inner()) = vec![log.into()];
        *f.dev.setup_end.lock().unwrap_or_else(|e| e.into_inner()) = Some(end);
        assert!(f.core.request_review(&me, None, "done").await.is_ok());
        let done = settled(&f.core, &mut rx).await;
        let done = done.map(|c| (c.state, c.command));
        assert_eq!(
            done,
            Some((state, "python3 -m pytest -q".to_owned())),
            "{log}"
        );
        crate::orchestration::auto_keep::run(&f.core, &sid("s2")).await;
        let is_kept = f.wt.files(ROOT).get("a.rs").map(String::as_str) == Some("two\n");
        assert_eq!(is_kept, kept, "{log}");
    }
}

/// A found check that cannot run without a sandbox (Linux without
/// bubblewrap) says "Not run", which lets Ovra keep: its end keeps the
/// work, as a passed check's does, even when nothing else looks again
/// (the turn's own end looked while it still ran).
#[tokio::test]
async fn a_found_check_that_cannot_run_here_keeps_when_it_ends() {
    let mut dev = FakeDevServers::default();
    dev.no_sandbox = true;
    dev.no_bare_pods = true;
    let f = checked_on(None, ScriptedAgent::new(say()), dev).await;
    f.fs.put(
        std::path::Path::new(ROOT),
        "test_a.py",
        "def test_a():\n    assert True\n",
    );
    let mut rx = f.core.subscribe();
    let me = worker(&f, &mut rx).await;
    assert!(f.core.request_review(&me, None, "done").await.is_ok());
    let done = settled(&f.core, &mut rx).await.map(|c| c.state);
    assert_eq!(done, Some(ReviewCheckState::NotRun));
    // Keep changes: Automatically, set without the switch's own look.
    let set = crate::agents::change_settings(f.core.project_store(), |s| {
        s.review_each = false;
        Ok(())
    });
    assert!(set.is_ok());
    let again = json!({"method": "review.run_check", "params": {"id": "r1"}});
    ok(&f.core, again).await;
    let kept = async {
        while f.wt.files(ROOT).get("a.rs").map(String::as_str) != Some("two\n") {
            if Core::next_event(&mut rx).await.is_none() {
                return false;
            }
        }
        true
    };
    let kept = tokio::time::timeout(std::time::Duration::from_secs(1), kept).await;
    assert_eq!(kept.ok(), Some(true));
}
