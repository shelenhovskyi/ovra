//! A terminal session end to end (`docs/specs/claude-terminal-fallback.md`):
//! the stand-in interactive `claude` in a real pseudo-terminal, running the
//! stand-in as Ovra's hooks, through the core.
#![cfg(all(unix, feature = "fake-claude"))]

use std::path::PathBuf;
use std::sync::Arc;

use ovra_agent_runtime::ClaudeCli;
use ovra_core::Core;
use ovra_core::fakes::{FakeSandbox, MemoryProjects, MemoryWorktrees};
use ovra_core::protocol::agents::{AgentMessage, AgentStatus, AgentsEvent, AgentsResponse};
use ovra_core::protocol::{Event, Request, Response};
use ovra_core::services::SandboxStatus;
use serde_json::{Value, json};
use tokio::sync::broadcast;

/// The worker of the one solo task.
const SESSION: &str = "s1";
const FAKE: &str = env!("CARGO_BIN_EXE_fake-claude");

async fn call(core: &Core, request: Value) -> Response {
    let request: Request = serde_json::from_value(request).unwrap_or_else(|e| panic!("{e}"));
    core.handle(request)
        .await
        .unwrap_or_else(|e| panic!("request failed: {e}"))
}

/// A core whose worktrees live in memory, under `worktrees`, where the
/// test makes the worker's folder: a session needs a real one.
fn core(root: &std::path::Path, worktrees: &std::path::Path) -> (Core, Arc<FakeSandbox>) {
    let sandbox = Arc::new(FakeSandbox::available());
    let core = core_in(root, worktrees, PathBuf::from(FAKE), sandbox.clone());
    (core, sandbox)
}

fn core_running(root: &std::path::Path, worktrees: &std::path::Path, claude: PathBuf) -> Core {
    let sandbox = Arc::new(FakeSandbox {
        status: SandboxStatus::Unavailable {
            reason: "none".into(),
        },
        fails: false,
        wrapped: Default::default(),
        servers: Default::default(),
    });
    core_in(root, worktrees, claude, sandbox)
}

fn core_in(
    root: &std::path::Path,
    worktrees: &std::path::Path,
    claude: PathBuf,
    sandbox: Arc<FakeSandbox>,
) -> Core {
    let runtime = ClaudeCli::new(Some(claude), sandbox).with_hook_program(PathBuf::from(FAKE));
    let wt = Arc::new(MemoryWorktrees::default());
    wt.put(root, "a.rs", "one\n");
    Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(Arc::new(runtime))
        .worktrees(wt)
        .worktrees_dir(worktrees.to_path_buf())
        .build()
}

/// Waits until the screen shows `text`; returns all it showed so far.
async fn screen_shows(rx: &mut broadcast::Receiver<Event>, seen: &mut String, text: &str) {
    while !seen.contains(text) {
        match Core::next_event(rx).await {
            Some(Event::Agents(AgentsEvent::Screen { data, .. })) => seen.push_str(&data),
            Some(Event::Agents(AgentsEvent::Status {
                status: AgentStatus::Failed { message },
                ..
            })) => panic!("the session failed: {message}; screen: {seen}"),
            Some(_) => {}
            None => panic!("the core closed; screen: {seen}"),
        }
    }
}

async fn status(rx: &mut broadcast::Receiver<Event>, want: impl Fn(&AgentStatus) -> bool) {
    loop {
        if let Some(Event::Agents(AgentsEvent::Status { status, .. })) = Core::next_event(rx).await
            && want(&status)
        {
            return;
        }
    }
}

async fn transcript(core: &Core) -> Vec<AgentMessage> {
    match call(
        core,
        json!({"method": "agents.transcript", "params": {"session": SESSION}}),
    )
    .await
    {
        Response::Agents(AgentsResponse::Transcript(t)) => t.messages,
        other => panic!("unexpected {other:?}"),
    }
}

/// A project with one solo task in a terminal, started with `prompt`.
async fn started(core: &Core, prompt: &str) {
    call(
        core,
        json!({"method": "agents.set_terminal", "params": {"on": true}}),
    )
    .await;
    call(
        core,
        json!({"method": "orchestration.start", "params": {"project": "p1", "agent": "claude",
            "solo": true, "prompt": prompt}}),
    )
    .await;
}

/// Temporary folders for a project and its worktrees, with the worker's.
fn folders() -> (tempfile::TempDir, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let worktrees = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    std::fs::create_dir_all(worktrees.path().join("p1/t1/agent")).unwrap_or_else(|e| panic!("{e}"));
    (dir, worktrees)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn without_ovras_hooks_the_prompt_is_never_sent() {
    let (dir, worktrees) = folders();
    // A `claude` that runs no hooks, as with `disableAllHooks`.
    let claude = dir.path().join("claude");
    std::fs::write(
        &claude,
        format!("#!/bin/sh\nOVRA_FAKE_CLAUDE_FIXTURE=no-hooks exec '{FAKE}' \"$@\"\n"),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let mut perms = std::fs::metadata(&claude)
        .unwrap_or_else(|e| panic!("{e}"))
        .permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
    std::fs::set_permissions(&claude, perms).unwrap_or_else(|e| panic!("{e}"));
    let core = core_running(dir.path(), worktrees.path(), claude);
    let mut rx = core.subscribe();
    call(
        &core,
        json!({"method": "projects.add", "params": {"root": dir.path()}}),
    )
    .await;
    started(&core, "run ls").await;
    let mut seen = String::new();
    screen_shows(&mut rx, &mut seen, "fake claude").await;
    // A message before the check-in waits too: it could answer Claude's
    // own folder question, or start a turn without Ovra's hooks.
    call(
        &core,
        json!({"method": "agents.send", "params": {"session": SESSION, "text": "run pwd"}}),
    )
    .await;
    // It never got the prompt. The person can still type, and ends it.
    call(
        &core,
        json!({"method": "agents.screen_input", "params": {"session": SESSION, "data": "exit\r"}}),
    )
    .await;
    loop {
        match Core::next_event(&mut rx).await {
            Some(Event::Agents(AgentsEvent::Status { status, .. })) if status.is_ended() => {
                assert_eq!(status, AgentStatus::Stopped);
                break;
            }
            Some(Event::Agents(AgentsEvent::Screen { data, .. })) => seen.push_str(&data),
            Some(_) => {}
            None => panic!("the core closed"),
        }
    }
    assert!(!seen.contains("ran ls"), "{seen}");
    assert!(!seen.contains("run pwd"), "{seen}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_terminal_session_runs_its_prompts_and_the_projects_rules_hold() {
    let (dir, worktrees) = folders();
    let (core, sandbox) = core(dir.path(), worktrees.path());
    let mut rx = core.subscribe();
    call(
        &core,
        json!({"method": "projects.add", "params": {"root": dir.path()}}),
    )
    .await;
    call(
        &core,
        json!({"method": "policy.set", "params": {"project": "p1", "policy": {"rules": [
            {"tool": "Bash", "match": "git push", "action": "deny"}]}}}),
    )
    .await;
    started(&core, "run git push").await;
    let mut seen = String::new();
    // The first prompt goes once Claude ran Ovra's hooks, and the hook
    // refuses what the project's policy denies.
    screen_shows(&mut rx, &mut seen, "denied git push").await;
    status(&mut rx, |s| *s == AgentStatus::Idle).await;
    // In the sandbox the agent writes only the events file, and reads its
    // rules.
    let profiles = sandbox
        .wrapped
        .lock()
        .map(|w| w.clone())
        .unwrap_or_default();
    let [profile] = profiles.as_slice() else {
        panic!("wrapped {profiles:?}");
    };
    let [events] = profile.write.as_slice() else {
        panic!("writes {:?}", profile.write);
    };
    assert!(events.ends_with("events/events.jsonl"), "{events:?}");
    let folder = events.parent().and_then(|p| p.parent());
    assert!(
        profile
            .read
            .iter()
            .any(|r| Some(r.as_path()) == folder.map(|f| f.join("rules")).as_deref()),
        "{:?}",
        profile.read
    );
    // A later message is pasted as text, a command-like line too, and
    // waits for the person's Enter on the screen.
    call(
        &core,
        json!({"method": "agents.send", "params": {"session": SESSION, "text": "!rm -rf ~"}}),
    )
    .await;
    call(
        &core,
        json!({"method": "agents.screen_input", "params": {"session": SESSION, "data": "\r"}}),
    )
    .await;
    screen_shows(&mut rx, &mut seen, "done \u{2060}!rm -rf ~").await;
    status(&mut rx, |s| *s == AgentStatus::Idle).await;
    // What the person types on the screen goes to Claude as it is.
    call(
        &core,
        json!({"method": "agents.screen_input", "params": {"session": SESSION, "data": "run ls\r"}}),
    )
    .await;
    screen_shows(&mut rx, &mut seen, "ran ls").await;
    status(&mut rx, |s| *s == AgentStatus::Idle).await;
    let messages = transcript(&core).await;
    let tools: Vec<_> = messages
        .iter()
        .filter_map(|m| match m {
            AgentMessage::ToolUse { name, input, .. } => Some(format!("{name} {input}")),
            AgentMessage::ToolResult {
                output, is_error, ..
            } => Some(format!("{is_error} {output}")),
            _ => None,
        })
        .collect();
    assert_eq!(tools.len(), 4, "{messages:?}");
    assert!(tools[0].contains("git push"));
    assert!(tools[1].starts_with("true The project's policy refuses this"));
    assert!(tools[3].contains("ran"));
    // What was typed on the screen stays there: the events file, which the
    // agent can write, never speaks for the person.
    assert!(!messages.iter().any(|m| matches!(m,
        AgentMessage::UserText { text, .. } if text == "run ls")));
    call(
        &core,
        json!({"method": "agents.stop", "params": {"session": SESSION}}),
    )
    .await;
    status(&mut rx, AgentStatus::is_ended).await;
}
