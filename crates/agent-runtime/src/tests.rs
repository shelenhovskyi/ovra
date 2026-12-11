//! Contract tests: recorded sessions (`fixtures/`) replayed against the
//! driver through the core, plus the process seam with a stand-in `claude`.

use ovra_core::fakes::wait;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use ovra_core::Core;
use ovra_core::fakes::MemoryProjects;
use ovra_core::protocol::agents::{AgentMessage, AgentStatus, AgentsEvent, AgentsResponse};
use ovra_core::protocol::{ErrorCode, Event, Request, Response};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use super::*;
use ovra_core::services::{BoxFuture, IdeTools, ToolCaller, ToolRole};

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn call(core: &Core, request: Value) -> Response {
    let request: Request = serde_json::from_value(request).unwrap_or_else(|e| panic!("{e}"));
    core.handle(request)
        .await
        .unwrap_or_else(|e| panic!("request failed: {e}"))
}

/// Whether `actual` has every field of `expected`, recursively.
fn contains(actual: &Value, expected: &Value) -> bool {
    match (actual, expected) {
        (Value::Object(a), Value::Object(e)) => e
            .iter()
            .all(|(k, v)| a.get(k).is_some_and(|a| contains(a, v))),
        _ => actual == expected,
    }
}

async fn wait_for(
    rx: &mut broadcast::Receiver<Event>,
    expected: &Value,
) -> std::result::Result<(), String> {
    loop {
        let event = Core::next_event(rx)
            .await
            .ok_or_else(|| "the core closed".to_owned())?;
        let event = serde_json::to_value(&event).map_err(|e| e.to_string())?;
        if contains(&event, expected) {
            return Ok(());
        }
    }
}

/// Plays the CLI side of a recorded session.
async fn fake_cli(
    steps: Vec<Value>,
    mut stdout: DuplexStream,
    stdin: DuplexStream,
    core: Core,
    mut events: broadcast::Receiver<Event>,
) -> std::result::Result<(), String> {
    let mut stdin = BufReader::new(stdin).lines();
    for (n, step) in steps.into_iter().enumerate() {
        let fail = |what: String| format!("step {}: {what}", n + 1);
        if let Some(line) = step.get("cli") {
            let mut bytes = line.to_string().into_bytes();
            bytes.push(b'\n');
            stdout
                .write_all(&bytes)
                .await
                .map_err(|e| fail(e.to_string()))?;
        } else if let Some(expected) = step.get("ovra") {
            let line = stdin.next_line().await.map_err(|e| fail(e.to_string()))?;
            let line = line.ok_or_else(|| fail("stdin closed".to_owned()))?;
            let actual: Value = serde_json::from_str(&line).map_err(|e| fail(e.to_string()))?;
            if &actual != expected {
                return Err(fail(format!("Ovra wrote {actual}, expected {expected}")));
            }
        } else if let Some(expected) = step.get("wait") {
            wait_for(&mut events, expected).await.map_err(fail)?;
        } else if let Some(request) = step.get("core") {
            call(&core, request.clone()).await;
        } else if step.get("hang").is_some() {
            return std::future::pending().await;
        } else {
            return Err(fail(format!("unknown step {step}")));
        }
    }
    match stdin.next_line().await {
        Ok(None) => Ok(()),
        Ok(Some(line)) => Err(format!("Ovra wrote {line} after the last step")),
        Err(e) => Err(e.to_string()),
    }
}

/// A runtime that connects the driver to [`fake_cli`] instead of a process.
#[derive(Debug, Default)]
struct Replay {
    steps: Vec<Value>,
    core: OnceLock<Core>,
    cli: Mutex<Option<JoinHandle<std::result::Result<(), String>>>>,
    ended: Arc<Mutex<Vec<Ended>>>,
    /// The IDE tools role the session gets, whatever the core asked for.
    ide: Option<ToolRole>,
    /// Relayed servers that could not start, by name, with why.
    relayed: Vec<(&'static str, &'static str)>,
    /// Relayed servers that run, taken by the first session.
    live: Mutex<Option<crate::relay::Servers>>,
}

impl AgentRuntime for Replay {
    fn start(&self, spec: AgentSpec, host: AgentHost) -> Result<Box<dyn RunningAgent>> {
        let core = self
            .core
            .get()
            .cloned()
            .unwrap_or_else(|| panic!("no core"));
        let (cli_stdout, ovra_stdout) = tokio::io::duplex(1 << 16);
        let (ovra_stdin, cli_stdin) = tokio::io::duplex(1 << 16);
        let events = core.subscribe();
        let (commands, rx) = mpsc::unbounded_channel();
        let cli = tokio::spawn(fake_cli(
            self.steps.clone(),
            cli_stdout,
            cli_stdin,
            core,
            events,
        ));
        *lock(&self.cli) = Some(cli);
        let ended = self.ended.clone();
        let ide = self.ide.or(spec.tools);
        let mut servers = lock(&self.live).take().unwrap_or_default();
        for (name, why) in &self.relayed {
            servers.add(
                (*name).to_owned(),
                crate::relay::Relay::failed((*why).to_owned()),
                None,
            );
        }
        tokio::spawn(async move {
            let end = driver::run(
                BufReader::new(ovra_stdout),
                ovra_stdin,
                driver::Session {
                    cwd: spec.cwd,
                    host: host.clone(),
                    ide,
                    rules: vec!["CLAUDE.md".to_owned()],
                    contain: None,
                    servers,
                },
                (spec.prompt, spec.images),
                rx,
            )
            .await;
            let status = match &end {
                Ended::Failed(message) => AgentStatus::Failed {
                    message: message.clone(),
                },
                Ended::Closed { .. } | Ended::Unresponsive => AgentStatus::Stopped,
            };
            lock(&ended).push(end);
            host.status(status);
        });
        Ok(Box::new(ClaudeProcess(commands)))
    }
}

fn steps(fixture: &str) -> Vec<Value> {
    fixture
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}")))
        .collect()
}

/// The project root of replayed sessions; the fixtures' paths start with `/w`.
const ROOT: &str = if cfg!(windows) { r"C:\w" } else { "/w" };

fn core_with(runtime: Arc<dyn AgentRuntime>) -> Core {
    Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(runtime)
        .build()
}

async fn start(core: &Core, root: &str, prompt: &str) {
    call(
        core,
        json!({"method": "projects.add", "params": {"root": root}}),
    )
    .await;
    call(
        core,
        json!({"method": "agents.start", "params": {
            "project": "p1", "agent": "claude", "mode": "direct", "prompt": prompt}}),
    )
    .await;
}

/// Waits until session `s1` ends and returns its final state.
async fn end(rx: &mut broadcast::Receiver<Event>) -> AgentStatus {
    loop {
        if let Some(Event::Agents(AgentsEvent::Status { status, .. })) = Core::next_event(rx).await
            && status.is_ended()
        {
            return status;
        }
    }
}

async fn transcript(core: &Core) -> Vec<AgentMessage> {
    match call(
        core,
        json!({"method": "agents.transcript", "params": {"session": "s1"}}),
    )
    .await
    {
        // When the core got each text is no part of what these tests check.
        Response::Agents(AgentsResponse::Transcript(t)) => t
            .messages
            .into_iter()
            .map(|mut m| {
                if let AgentMessage::UserText { at_ms, .. }
                | AgentMessage::AssistantText { at_ms, .. } = &mut m
                {
                    *at_ms = None;
                }
                m
            })
            .collect(),
        other => panic!("unexpected {other:?}"),
    }
}

/// The prompt a recorded session starts with: Ovra's first user line.
fn prompt(steps: &[Value]) -> String {
    steps
        .iter()
        .filter_map(|step| step.get("ovra"))
        .find(|line| line["type"] == "user")
        .and_then(|line| line.pointer("/message/content"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("the fixture sends no prompt"))
        .to_owned()
}

/// Replays a fixture to its end and returns the session's transcript.
async fn replay(fixture: &str) -> (Vec<AgentMessage>, Vec<Ended>) {
    replay_steps(steps(fixture)).await
}

/// Replays `steps`, a fixture's steps a test may have changed.
async fn replay_steps(steps: Vec<Value>) -> (Vec<AgentMessage>, Vec<Ended>) {
    let prompt = prompt(&steps);
    let runtime = Arc::new(Replay {
        steps,
        ..Replay::default()
    });
    let core = core_with(runtime.clone());
    let _ = runtime.core.set(core.clone());
    let mut rx = core.subscribe();
    start(&core, ROOT, &prompt).await;
    let cli = lock(&runtime.cli).take();
    match cli {
        Some(cli) => cli
            .await
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|e| panic!("{e}")),
        None => panic!("the session did not start"),
    }
    assert_eq!(end(&mut rx).await, AgentStatus::Stopped);
    let ended = std::mem::take(&mut *lock(&runtime.ended));
    (transcript(&core).await, ended)
}

// Sessions recorded from the real CLI by the live suite (tests/agents).

const EDIT_ALLOWED: &str = include_str!("../fixtures/edit_allowed.jsonl");
const DENIED_OUTSIDE_FOLDER: &str = include_str!("../fixtures/denied_outside_folder.jsonl");
const INTERRUPTED: &str = include_str!("../fixtures/interrupted.jsonl");
const SUBAGENT: &str = include_str!("../fixtures/subagent.jsonl");

#[test]
fn recorded_sessions_hold_no_local_paths_or_keys() {
    for fixture in [EDIT_ALLOWED, DENIED_OUTSIDE_FOLDER, INTERRUPTED, SUBAGENT] {
        for leak in ["/root/", "/Users/", "/tmp/", "/private/", "sk-ant-"] {
            let found = fixture.lines().find(|line| line.contains(leak));
            assert!(found.is_none(), "{leak} in {found:?}");
        }
    }
}

#[test]
fn a_saved_claude_tool_call_gets_its_terms() {
    let sandbox = ovra_core::fakes::FakeSandbox {
        status: SandboxStatus::Unavailable {
            reason: "none".into(),
        },
        fails: false,
        wrapped: Default::default(),
        servers: Default::default(),
        exts: Default::default(),
    };
    let runtime = ClaudeCli::new(None, Arc::new(sandbox));
    let call = runtime.tool_call(AgentKind::Claude, "Bash", &json!({"command": "ls"}));
    assert_eq!(
        call,
        ToolCall {
            kind: ovra_core::protocol::agents::ToolKind::Execute,
            command: Some("ls".into()),
            ..ToolCall::default()
        }
    );
}

#[tokio::test]
async fn an_allowed_edit_and_an_allowed_command_over_two_turns() {
    let (transcript, ended) = replay(EDIT_ALLOWED).await;
    assert_eq!(ended, [Ended::Closed { stopped: true }]);
    insta::assert_json_snapshot!(transcript);
}

#[tokio::test]
async fn a_write_outside_the_folder_is_asked_about_and_denied_with_a_message() {
    let steps = steps(DENIED_OUTSIDE_FOLDER);
    let hook_asks = steps.iter().filter_map(|s| s.get("ovra")).any(|line| {
        line.pointer("/response/response/hookSpecificOutput/permissionDecision")
            == Some(&json!("ask"))
    });
    assert!(hook_asks, "the policy hook did not ask");
    // The person sees why the CLI asks: the wait holds only when the
    // request carries the recorded `decision_reason`.
    let steps = steps
        .into_iter()
        .map(|mut step| {
            if step.pointer("/wait/type") == Some(&json!("permissions.requested")) {
                step["wait"]["data"]["reason"] = json!({
                    "text": "Ovra asks before an agent changes files outside its folder.",
                    "kind": "hook",
                });
            }
            step
        })
        .collect();
    let (transcript, ended) = replay_steps(steps).await;
    assert_eq!(ended, [Ended::Closed { stopped: true }]);
    insta::assert_json_snapshot!(transcript);
}

#[tokio::test]
async fn an_interrupt_ends_the_turn_and_keeps_the_session() {
    let (transcript, ended) = replay(INTERRUPTED).await;
    assert_eq!(ended, [Ended::Closed { stopped: true }]);
    let turns = transcript
        .iter()
        .filter(|m| matches!(m, AgentMessage::TurnEnd { .. }))
        .count();
    assert_eq!(turns, 2);
    // The person stopped it: no error, so the turn does not read as failed.
    assert!(transcript.contains(&AgentMessage::Interrupted));
    let errors = transcript
        .iter()
        .filter(|m| matches!(m, AgentMessage::Error { .. }))
        .count();
    assert_eq!(errors, 0);
    insta::assert_json_snapshot!(transcript);
}

#[tokio::test]
async fn a_subagents_messages_name_their_parent() {
    let (transcript, ended) = replay(SUBAGENT).await;
    assert_eq!(ended, [Ended::Closed { stopped: true }]);
    let parented = transcript.iter().any(|m| {
        matches!(
            m,
            AgentMessage::ToolUse {
                parent: Some(_),
                ..
            } | AgentMessage::ToolResult {
                parent: Some(_),
                ..
            }
        )
    });
    assert!(parented, "no message names its parent");
    insta::assert_json_snapshot!(transcript);
}

const INIT: &str = r#"{"ovra":{"type":"control_request","request_id":"init","request":{"subtype":"initialize","hooks":{"PreToolUse":[{"matcher":null,"hookCallbackIds":["ovra_policy"]}],"PostToolUse":[{"matcher":null,"hookCallbackIds":["ovra_after"]}],"PostToolUseFailure":[{"matcher":null,"hookCallbackIds":["ovra_after"]}]}}}}
{"cli":{"type":"control_response","response":{"subtype":"success","request_id":"init","response":{}}}}"#;

#[tokio::test]
async fn a_failed_initialize_fails_the_session() {
    let runtime = Arc::new(Replay {
        steps: steps(concat!(
            r#"{"ovra":{"type":"control_request","request_id":"init","request":{"subtype":"initialize","hooks":{"PreToolUse":[{"matcher":null,"hookCallbackIds":["ovra_policy"]}],"PostToolUse":[{"matcher":null,"hookCallbackIds":["ovra_after"]}],"PostToolUseFailure":[{"matcher":null,"hookCallbackIds":["ovra_after"]}]}}}}"#,
            "\n",
            r#"{"cli":{"type":"control_response","response":{"subtype":"error","request_id":"init","error":"bad hooks"}}}"#,
        )),
        ..Replay::default()
    });
    let core = core_with(runtime.clone());
    let _ = runtime.core.set(core.clone());
    let mut rx = core.subscribe();
    start(&core, ROOT, "hi").await;
    assert_eq!(
        end(&mut rx).await,
        AgentStatus::Failed {
            message: "claude did not start the session: bad hooks".into()
        }
    );
}

/// The hook is the only place a call the user's settings already allow
/// meets the project's policy.
#[tokio::test]
async fn the_hook_refuses_what_the_projects_policy_denies() {
    let runtime = Arc::new(Replay {
        steps: steps(&format!(
            "{INIT}\n{}",
            concat!(
                r#"{"ovra":{"type":"user","message":{"role":"user","content":"hi"}}}"#,
                "\n",
                r#"{"core":{"method":"policy.set","params":{"project":"p1","policy":{"rules":[{"tool":"WebFetch","action":"deny"}]}}}}"#,
                "\n",
                r#"{"cli":{"type":"control_request","request_id":"h1","request":{"subtype":"hook_callback","callback_id":"ovra_policy","input":{"hook_event_name":"PreToolUse","tool_name":"WebFetch","tool_input":{"url":"https://example.com"},"tool_use_id":"toolu_01"}}}}"#,
                "\n",
                r#"{"ovra":{"response":{"request_id":"h1","response":{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"The project's policy refuses this (WebFetch). Ask the person if it is needed."}},"subtype":"success"},"type":"control_response"}}"#,
                "\n",
                r#"{"core":{"method":"agents.stop","params":{"session":"s1"}}}"#,
                "\n",
                r#"{"ovra":{"request":{"subtype":"interrupt"},"request_id":"interrupt1","type":"control_request"}}"#,
                "\n",
                r#"{"cli":{"type":"control_response","response":{"subtype":"success","request_id":"interrupt1","response":{"still_queued":[]}}}}"#,
            )
        )),
        ..Replay::default()
    });
    let core = core_with(runtime.clone());
    let _ = runtime.core.set(core.clone());
    let mut rx = core.subscribe();
    start(&core, ROOT, "hi").await;
    let cli = lock(&runtime.cli).take();
    match cli {
        Some(cli) => cli
            .await
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|e| panic!("{e}")),
        None => panic!("the session did not start"),
    }
    assert_eq!(end(&mut rx).await, AgentStatus::Stopped);
}

/// Other Claude sessions are out of reach before the core is asked; the
/// session's own subagent, once an `Agent` call started it, is not.
#[tokio::test]
async fn the_hook_lets_messages_reach_only_the_sessions_own_subagents() {
    let pre = |id: &str, tool: &str, input: &str| {
        format!(
            r#"{{"cli":{{"type":"control_request","request_id":"{id}","request":{{"subtype":"hook_callback","callback_id":"ovra_policy","input":{{"hook_event_name":"PreToolUse","tool_name":"{tool}","tool_input":{input},"tool_use_id":"toolu_{id}"}}}}}}}}"#
        )
    };
    let answer = |id: &str, output: serde_json::Value| {
        serde_json::json!({"ovra": {"response": {"request_id": id, "response": output,
            "subtype": "success"}, "type": "control_response"}})
        .to_string()
    };
    let deny = serde_json::json!({"hookSpecificOutput": {"hookEventName": "PreToolUse",
        "permissionDecision": "deny", "permissionDecisionReason": crate::peers::REFUSED}});
    let lines = [
        r#"{"ovra":{"type":"user","message":{"role":"user","content":"hi"}}}"#.to_owned(),
        pre("h1", "ListAgents", "{}"),
        answer("h1", deny.clone()),
        pre("h2", "SendMessage", r#"{"to":"a1","message":"ping"}"#),
        answer("h2", deny),
        r#"{"cli":{"type":"control_request","request_id":"h3","request":{"subtype":"hook_callback","callback_id":"ovra_after","input":{"hook_event_name":"PostToolUse","tool_name":"Agent","tool_input":{"prompt":"x"},"tool_response":{"status":"async_launched","agentId":"a1"},"tool_use_id":"toolu_03"}}}}"#.to_owned(),
        answer("h3", serde_json::json!({})),
        pre("h4", "SendMessage", r#"{"to":"a1","message":"ping"}"#),
        answer("h4", serde_json::json!({})),
        r#"{"core":{"method":"agents.stop","params":{"session":"s1"}}}"#.to_owned(),
        r#"{"ovra":{"request":{"subtype":"interrupt"},"request_id":"interrupt1","type":"control_request"}}"#.to_owned(),
        r#"{"cli":{"type":"control_response","response":{"subtype":"success","request_id":"interrupt1","response":{"still_queued":[]}}}}"#.to_owned(),
    ];
    let runtime = Arc::new(Replay {
        steps: steps(&format!("{INIT}\n{}", lines.join("\n"))),
        ..Replay::default()
    });
    let core = core_with(runtime.clone());
    let _ = runtime.core.set(core.clone());
    let mut rx = core.subscribe();
    start(&core, ROOT, "hi").await;
    let cli = lock(&runtime.cli).take();
    match cli {
        Some(cli) => cli
            .await
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|e| panic!("{e}")),
        None => panic!("the session did not start"),
    }
    assert_eq!(end(&mut rx).await, AgentStatus::Stopped);
}

/// After each call the CLI asks whether Ovra has words for the agent; with
/// nothing stopped there are none (`docs/specs/stuck-commands.md`).
#[tokio::test]
async fn the_after_hook_adds_nothing_when_ovra_stopped_nothing() {
    let runtime = Arc::new(Replay {
        steps: steps(&format!(
            "{INIT}\n{}",
            concat!(
                r#"{"ovra":{"type":"user","message":{"role":"user","content":"hi"}}}"#,
                "\n",
                r#"{"cli":{"type":"control_request","request_id":"h1","request":{"subtype":"hook_callback","callback_id":"ovra_after","input":{"hook_event_name":"PostToolUse","tool_name":"Bash","tool_input":{"command":"ls"},"tool_use_id":"toolu_01"}}}}"#,
                "\n",
                r#"{"ovra":{"response":{"request_id":"h1","response":{},"subtype":"success"},"type":"control_response"}}"#,
                "\n",
                r#"{"core":{"method":"agents.stop","params":{"session":"s1"}}}"#,
                "\n",
                r#"{"ovra":{"request":{"subtype":"interrupt"},"request_id":"interrupt1","type":"control_request"}}"#,
                "\n",
                r#"{"cli":{"type":"control_response","response":{"subtype":"success","request_id":"interrupt1","response":{"still_queued":[]}}}}"#,
            )
        )),
        ..Replay::default()
    });
    let core = core_with(runtime.clone());
    let _ = runtime.core.set(core.clone());
    let mut rx = core.subscribe();
    start(&core, ROOT, "hi").await;
    let cli = lock(&runtime.cli).take();
    match cli {
        Some(cli) => cli
            .await
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|e| panic!("{e}")),
        None => panic!("the session did not start"),
    }
    assert_eq!(end(&mut rx).await, AgentStatus::Stopped);
}

/// An ask rule holds for calls the user's settings allow: the hook has the
/// CLI ask, which then asks Ovra through `can_use_tool`.
#[tokio::test]
async fn the_hook_asks_about_what_the_projects_policy_asks_about() {
    let runtime = Arc::new(Replay {
        steps: steps(&format!(
            "{INIT}\n{}",
            concat!(
                r#"{"ovra":{"type":"user","message":{"role":"user","content":"hi"}}}"#,
                "\n",
                r#"{"core":{"method":"policy.set","params":{"project":"p1","policy":{"rules":[{"tool":"Bash","match":"git push","action":"ask"},{"tool":"Bash","match":"git push","action":"auto"}]}}}}"#,
                "\n",
                r#"{"cli":{"type":"control_request","request_id":"h1","request":{"subtype":"hook_callback","callback_id":"ovra_policy","input":{"hook_event_name":"PreToolUse","tool_name":"Bash","tool_input":{"command":"git push"},"tool_use_id":"toolu_01"}}}}"#,
                "\n",
                r#"{"ovra":{"response":{"request_id":"h1","response":{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"ask","permissionDecisionReason":"The project's policy asks the person first (Bash(git push))."}},"subtype":"success"},"type":"control_response"}}"#,
                "\n",
                r#"{"core":{"method":"agents.stop","params":{"session":"s1"}}}"#,
                "\n",
                r#"{"ovra":{"request":{"subtype":"interrupt"},"request_id":"interrupt1","type":"control_request"}}"#,
                "\n",
                r#"{"cli":{"type":"control_response","response":{"subtype":"success","request_id":"interrupt1","response":{"still_queued":[]}}}}"#,
            )
        )),
        ..Replay::default()
    });
    let core = core_with(runtime.clone());
    let _ = runtime.core.set(core.clone());
    let mut rx = core.subscribe();
    start(&core, ROOT, "hi").await;
    let cli = lock(&runtime.cli).take();
    match cli {
        Some(cli) => cli
            .await
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|e| panic!("{e}")),
        None => panic!("the session did not start"),
    }
    assert_eq!(end(&mut rx).await, AgentStatus::Stopped);
}

/// The agent's first line says whether Claude's auto mode decides its
/// calls; in it the hook lets through only what the classifier decides,
/// not a change to Ovra's own rules (ADR 0032).
#[tokio::test]
async fn the_init_line_says_whether_claudes_auto_mode_decides() {
    let runtime = Arc::new(Replay {
        steps: steps(&format!(
            "{INIT}\n{}",
            concat!(
                r#"{"ovra":{"type":"user","message":{"role":"user","content":"hi"}}}"#,
                "\n",
                r#"{"core":{"method":"agents.set_access","params":{"session":"s1","level":"auto","run_waiting":[]}}}"#,
                "\n",
                r#"{"cli":{"type":"system","subtype":"init","session_id":"x","permissionMode":"auto"}}"#,
                "\n",
                r#"{"cli":{"type":"control_request","request_id":"h1","request":{"subtype":"hook_callback","callback_id":"ovra_policy","input":{"hook_event_name":"PreToolUse","tool_name":"Edit","tool_input":{"file_path":".ovra/servers.json"},"tool_use_id":"toolu_01"}}}}"#,
                "\n",
                r#"{"ovra":{"response":{"request_id":"h1","response":{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"ask","permissionDecisionReason":"Ovra decides this call (ADR 0032)."}},"subtype":"success"},"type":"control_response"}}"#,
                "\n",
                r#"{"cli":{"type":"system","subtype":"init","session_id":"x","permissionMode":"default"}}"#,
                "\n",
                r#"{"cli":{"type":"control_request","request_id":"h2","request":{"subtype":"hook_callback","callback_id":"ovra_policy","input":{"hook_event_name":"PreToolUse","tool_name":"Edit","tool_input":{"file_path":".ovra/servers.json"},"tool_use_id":"toolu_02"}}}}"#,
                "\n",
                r#"{"ovra":{"response":{"request_id":"h2","response":{},"subtype":"success"},"type":"control_response"}}"#,
                "\n",
                r#"{"core":{"method":"agents.stop","params":{"session":"s1"}}}"#,
                "\n",
                r#"{"ovra":{"request":{"subtype":"interrupt"},"request_id":"interrupt1","type":"control_request"}}"#,
                "\n",
                r#"{"cli":{"type":"control_response","response":{"subtype":"success","request_id":"interrupt1","response":{"still_queued":[]}}}}"#,
            )
        )),
        ..Replay::default()
    });
    let core = core_with(runtime.clone());
    let _ = runtime.core.set(core.clone());
    let mut rx = core.subscribe();
    start(&core, ROOT, "hi").await;
    let cli = lock(&runtime.cli).take();
    match cli {
        Some(cli) => cli
            .await
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|e| panic!("{e}")),
        None => panic!("the session did not start"),
    }
    assert_eq!(end(&mut rx).await, AgentStatus::Stopped);
}

/// In Claude's auto mode a write the core leaves to the classifier (Claude's
/// own memory, outside the task's folder) passes the hook: no folder rule of
/// the hook's own asks on top (ADR 0032, amendment 2026-12-08).
#[tokio::test]
async fn in_auto_mode_a_write_the_classifier_decides_passes_the_hook() {
    let runtime = Arc::new(Replay {
        steps: steps(&format!(
            "{INIT}\n{}",
            concat!(
                r#"{"ovra":{"type":"user","message":{"role":"user","content":"hi"}}}"#,
                "\n",
                r#"{"core":{"method":"agents.set_access","params":{"session":"s1","level":"auto","run_waiting":[]}}}"#,
                "\n",
                r#"{"cli":{"type":"system","subtype":"init","session_id":"x","permissionMode":"auto"}}"#,
                "\n",
                r#"{"cli":{"type":"control_request","request_id":"h1","request":{"subtype":"hook_callback","callback_id":"ovra_policy","input":{"hook_event_name":"PreToolUse","tool_name":"Write","tool_input":{"file_path":"/home/me/.claude-work/projects/-w-p/memory/notes.md","content":"x"},"tool_use_id":"toolu_01"}}}}"#,
                "\n",
                r#"{"ovra":{"response":{"request_id":"h1","response":{},"subtype":"success"},"type":"control_response"}}"#,
                "\n",
                r#"{"core":{"method":"agents.stop","params":{"session":"s1"}}}"#,
                "\n",
                r#"{"ovra":{"request":{"subtype":"interrupt"},"request_id":"interrupt1","type":"control_request"}}"#,
                "\n",
                r#"{"cli":{"type":"control_response","response":{"subtype":"success","request_id":"interrupt1","response":{"still_queued":[]}}}}"#,
            )
        )),
        ..Replay::default()
    });
    let core = core_with(runtime.clone());
    let _ = runtime.core.set(core.clone());
    let mut rx = core.subscribe();
    start(&core, ROOT, "hi").await;
    let cli = lock(&runtime.cli).take();
    match cli {
        Some(cli) => cli
            .await
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|e| panic!("{e}")),
        None => panic!("the session did not start"),
    }
    assert_eq!(end(&mut rx).await, AgentStatus::Stopped);
}

#[tokio::test(start_paused = true)]
async fn a_process_that_ignores_a_stop_is_given_up_on() {
    let runtime = Arc::new(Replay {
        steps: steps(&format!(
            "{INIT}\n{}",
            concat!(
                r#"{"ovra":{"type":"user","message":{"role":"user","content":"hi"}}}"#,
                "\n",
                r#"{"core":{"method":"agents.stop","params":{"session":"s1"}}}"#,
                "\n",
                r#"{"hang":true}"#,
            )
        )),
        ..Replay::default()
    });
    let core = core_with(runtime.clone());
    let _ = runtime.core.set(core.clone());
    let mut rx = core.subscribe();
    let started = tokio::time::Instant::now();
    start(&core, ROOT, "hi").await;
    assert_eq!(end(&mut rx).await, AgentStatus::Stopped);
    assert!(started.elapsed() >= driver::STOP_GRACE);
    assert_eq!(*lock(&runtime.ended), [Ended::Unresponsive]);
}

/// A stand-in `claude`: a shell script, so the real process seam is tested
/// without the real CLI.
#[cfg(unix)]
mod process {
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    use super::*;

    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("ovra-agent-runtime-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
            Self(dir)
        }

        /// Writes an executable `claude` that prints `version` and runs `body`.
        fn claude(&self, version: &str, body: &str) -> PathBuf {
            let path = self.0.join("claude");
            let script = format!(
                "#!/bin/sh\nif [ \"$1\" = --version ]; then echo '{version}'; exit 0; fi\n\
                 if [ \"$1\" = auth ]; then cat \"$0.auth\" 2>/dev/null; exit 0; fi\n\
                 case \"$*\" in *--fork-session*) ;; *--no-session-persistence*)\n\
                 echo \"$@\" > \"$0.named\"; cat > /dev/null\n\
                 echo '{{\"type\":\"result\",\"is_error\":false,\"result\":\"Say hi.\"}}'; exit 0;;\n\
                 esac\n\
                 pwd > \"$0.cwd\"; echo \"$@\" > \"$0.args\"\n{body}\n"
            );
            std::fs::write(&path, script).unwrap_or_else(|e| panic!("{e}"));
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                .unwrap_or_else(|e| panic!("{e}"));
            path
        }

        fn read(&self, name: &str) -> String {
            std::fs::read_to_string(self.0.join(name)).unwrap_or_else(|e| panic!("{e}"))
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Waits until the agent named the task (`naming` in the core).
    async fn wait_named(rx: &mut broadcast::Receiver<Event>) -> String {
        loop {
            if let Some(Event::Agents(AgentsEvent::Renamed { title, .. })) =
                Core::next_event(rx).await
            {
                return title;
            }
        }
    }

    async fn wait_idle(rx: &mut broadcast::Receiver<Event>) {
        loop {
            if let Some(Event::Agents(AgentsEvent::Status {
                status: AgentStatus::Idle,
                ..
            })) = Core::next_event(rx).await
            {
                return;
            }
        }
    }

    #[tokio::test]
    async fn a_terminal_continues_a_conversation_with_the_persons_own_claude() {
        use ovra_core::services::{AgentRuntime, ResumeCommand};
        let dir = Dir::new("resume-command");
        let claude = dir.claude("2.1.331 (Claude Code)", "true");
        let runtime = ClaudeCli::new(None, unsandboxed());
        let resume = |id: &str| ResumeCommand {
            agent: AgentKind::Claude,
            id: id.to_owned(),
            cwd: dir.0.clone(),
            executable: Some(claude.clone()),
            config_dir: Some(dir.0.join("work-account")),
            trusted: false,
        };
        let line = runtime
            .resume_command(resume("abc-1"))
            .await
            .expect("a command");
        assert_eq!(line.program, claude);
        assert_eq!(
            line.args,
            [
                "--resume",
                "abc-1",
                "--setting-sources",
                "user",
                "--strict-mcp-config"
            ]
        );
        assert_eq!(line.cwd, dir.0);
        assert!(line.env.contains(&("CLAUDECODE".into(), None)));
        assert!(line.env.contains(&(
            "CLAUDE_CONFIG_DIR".into(),
            Some(dir.0.join("work-account").into_os_string())
        )));
        let refused = runtime
            .resume_command(resume("--help"))
            .await
            .expect_err("refused");
        assert_eq!(refused.code, ErrorCode::BadRequest);
    }

    const ONE_TURN: &str = r#"read init
echo '{"type":"control_response","response":{"subtype":"success","request_id":"init","response":{}}}'
read prompt
echo '{"type":"system","subtype":"init","session_id":"x"}'
echo '{"type":"assistant","message":{"content":[{"type":"text","text":"hello from sh"}]}}'
echo '{"type":"result","subtype":"success","usage":{"input_tokens":1,"output_tokens":2}}'"#;

    async fn run(dir: &Dir, claude: &Path) -> (Core, broadcast::Receiver<Event>) {
        let core = core_with(Arc::new(ClaudeCli::new(
            Some(claude.to_owned()),
            unsandboxed(),
        )));
        let rx = core.subscribe();
        start(&core, &dir.0.to_string_lossy(), "hi").await;
        (core, rx)
    }

    #[tokio::test]
    async fn a_session_runs_the_executable_with_the_safe_flags() {
        let dir = Dir::new("ok");
        let claude = dir.claude(
            "2.1.331 (Claude Code)",
            &format!("{ONE_TURN}\ncat > /dev/null"),
        );
        let (core, mut rx) = run(&dir, &claude).await;
        wait_idle(&mut rx).await;
        // After the first turn the agent names the task, on Haiku, keeping nothing.
        assert_eq!(wait_named(&mut rx).await, "Say hi");
        let named = dir.read("claude.named");
        assert!(
            named.contains(
                r#"--no-session-persistence --settings {"crossSessionInbound":"refuse"} --model haiku --tools"#
            ),
            "{named}"
        );
        assert!(
            !named.contains("--resume") && !named.contains("--bare"),
            "{named}"
        );
        let texts: Vec<_> = transcript(&core).await;
        assert!(texts.contains(&AgentMessage::AssistantText {
            at_ms: None,
            text: "hello from sh".into(),
            parent: None
        }));
        assert_eq!(sessions(&core).await[0].sandbox, None);
        call(
            &core,
            json!({"method": "agents.stop", "params": {"session": "s1"}}),
        )
        .await;
        assert_eq!(end(&mut rx).await, AgentStatus::Stopped);
        let args = dir.read("claude.args");
        assert!(args.starts_with("-p --input-format stream-json"), "{args}");
        assert!(args.contains("--setting-sources user --strict-mcp-config"));
        assert!(!args.contains("--bare"));
        let cwd = PathBuf::from(dir.read("claude.cwd").trim());
        assert_eq!(cwd.canonicalize().ok(), dir.0.canonicalize().ok());
    }

    async fn setup(core: &Core) -> AgentSetup {
        match call(
            core,
            json!({"method": "agents.setup", "params": {"agent": "claude"}}),
        )
        .await
        {
            Response::Agents(AgentsResponse::Setup(setup)) => setup,
            other => panic!("unexpected {other:?}"),
        }
    }

    #[tokio::test]
    async fn setup_without_claude_says_how_to_install_it_here() {
        use ovra_core::protocol::agents::SetupState;
        let dir = Dir::new("setup-missing");
        let core = core_with(Arc::new(ClaudeCli::new(
            Some(dir.0.join("no-claude")),
            unsandboxed(),
        )));
        let missing = setup(&core).await;
        assert_eq!(missing.state, SetupState::NotFound);
        let hint = missing.install.unwrap_or_else(|| panic!("no install hint"));
        assert!(
            hint.command.contains("https://claude.ai/install."),
            "{hint:?}"
        );
    }

    #[tokio::test]
    async fn setup_reports_the_version_and_the_sign_in_state() {
        use ovra_core::protocol::agents::SetupState;
        let dir = Dir::new("setup");
        let claude = dir.claude("2.1.400 (Claude Code)", "exit 0");
        let core = core_with(Arc::new(ClaudeCli::new(
            Some(claude.clone()),
            unsandboxed(),
        )));
        let ready = setup(&core).await;
        assert_eq!(ready.state, SetupState::Ready);
        assert_eq!(ready.version.as_deref(), Some("2.1.400"));
        assert_eq!(ready.install, None);
        assert_eq!(
            ready.executable,
            Some(claude.to_string_lossy().into_owned())
        );
        std::fs::write(dir.0.join("claude.auth"), r#"{"loggedIn": false}"#)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(setup(&core).await.state, SetupState::SignedOut);
        let old = dir.claude("2.0.1", "exit 0");
        let saved = call(
            &core,
            json!({"method": "agents.set_path", "params": {"agent": "claude", "path": old}}),
        )
        .await;
        let Response::Agents(AgentsResponse::Setup(outdated)) = saved else {
            panic!("unexpected {saved:?}");
        };
        assert_eq!(outdated.version.as_deref(), Some("2.0.1"));
        assert!(matches!(outdated.state, SetupState::Outdated { .. }));
        // A path that leads nowhere is refused and the saved one stays.
        let gone = dir.0.join("claude-work");
        let refused = core
            .handle(serde_json::from_value::<Request>(json!({"method": "agents.set_path", "params": {"agent": "claude", "path": gone}})).unwrap_or_else(|e| panic!("{e}")))
            .await;
        let Err(error) = refused else {
            panic!("unexpected {refused:?}");
        };
        assert!(error.message.contains("shell alias"), "{error:?}");
        assert_eq!(
            setup(&core).await.path,
            Some(old.to_string_lossy().into_owned())
        );
    }

    #[tokio::test]
    async fn each_account_is_checked_and_run_in_its_own_folder() {
        use ovra_core::protocol::agents::{Billing, SetupState};
        let dir = Dir::new("accounts");
        // Answers `auth status` from the account's folder, if it has one.
        let claude = dir.0.join("claude");
        let script = format!(
            "#!/bin/sh\nif [ \"$1\" = --version ]; then echo '2.1.400'; exit 0; fi\n\
             if [ \"$1\" = auth ]; then cat \"${{CLAUDE_CONFIG_DIR:-$0.default}}/auth\"; exit 0; fi\n\
             echo \"${{CLAUDE_CONFIG_DIR:-none}}\" > \"$0.config\"\n{ONE_TURN}\ncat > /dev/null\n"
        );
        std::fs::write(&claude, script).unwrap_or_else(|e| panic!("{e}"));
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755))
            .unwrap_or_else(|e| panic!("{e}"));
        let default = dir.0.join("claude.default");
        let work = dir.0.join(".claude-work");
        for (folder, auth) in [
            (&default, r#"{"loggedIn": true, "authMethod": "claude.ai"}"#),
            (&work, r#"{"loggedIn": true, "authMethod": "api_key"}"#),
        ] {
            std::fs::create_dir_all(folder).unwrap_or_else(|e| panic!("{e}"));
            std::fs::write(folder.join("auth"), auth).unwrap_or_else(|e| panic!("{e}"));
        }
        let core = core_with(Arc::new(ClaudeCli::new(Some(claude), unsandboxed())));
        let save = |name: &str, folder: &std::path::Path| {
            json!({"method": "agents.save_account", "params": {"account": {
                "id": "", "name": name, "config_dir": folder}}})
        };
        call(&core, save("Work", &work)).await;
        let overview = call(&core, save("New", &dir.0.join(".claude-new"))).await;
        let Response::Agents(AgentsResponse::Accounts(overview)) = overview else {
            panic!("unexpected {overview:?}");
        };
        let states: Vec<_> = overview
            .accounts
            .iter()
            .map(|a| (a.setup.state.clone(), a.setup.billing.clone()))
            .collect();
        assert_eq!(
            states,
            [
                (SetupState::Ready, Some(Billing::Subscription)),
                (SetupState::Ready, Some(Billing::ApiKey)),
                (SetupState::SignedOut, None),
            ]
        );
        // The folder that does not exist yet was not made by asking.
        assert!(!dir.0.join(".claude-new").exists());

        let mut rx = core.subscribe();
        call(
            &core,
            json!({"method": "projects.add", "params": {"root": dir.0}}),
        )
        .await;
        call(
            &core,
            json!({"method": "agents.start", "params": {
                "project": "p1", "agent": "claude", "mode": "direct", "prompt": "hi",
                "account": "account-1"}}),
        )
        .await;
        wait_idle(&mut rx).await;
        assert_eq!(dir.read("claude.config").trim(), work.to_string_lossy());
    }

    #[tokio::test]
    async fn a_trusted_project_loads_its_own_settings() {
        let dir = Dir::new("trusted");
        let claude = dir.claude("2.1.331", &format!("{ONE_TURN}\ncat > /dev/null"));
        let core = core_with(Arc::new(ClaudeCli::new(Some(claude), unsandboxed())));
        let mut rx = core.subscribe();
        start(&core, &dir.0.to_string_lossy(), "hi").await;
        wait_idle(&mut rx).await;
        assert!(
            dir.read("claude.args")
                .contains("--setting-sources user --strict")
        );
        call(
            &core,
            json!({"method": "agents.stop", "params": {"session": "s1"}}),
        )
        .await;
        end(&mut rx).await;
        let review = call(
            &core,
            json!({"method": "agents.project_config", "params": {"project": "p1"}}),
        )
        .await;
        let Response::Agents(AgentsResponse::ProjectConfig(review)) = review else {
            panic!("unexpected {review:?}");
        };
        let fingerprint = review.current.fingerprint;
        call(
            &core,
            json!({"method": "projects.trust", "params": {
                "id": "p1", "trusted": true, "fingerprint": fingerprint}}),
        )
        .await;
        call(
            &core,
            json!({"method": "agents.start", "params": {
                "project": "p1", "agent": "claude", "mode": "direct", "prompt": "again"}}),
        )
        .await;
        wait_idle(&mut rx).await;
        let args = dir.read("claude.args");
        assert!(
            args.contains("--setting-sources user,project,local --strict"),
            "{args}"
        );
    }

    fn unsandboxed() -> Arc<dyn ovra_core::services::Sandbox> {
        Arc::new(ovra_core::fakes::FakeSandbox {
            status: ovra_core::services::SandboxStatus::Unavailable {
                reason: "none".into(),
            },
            fails: false,
            wrapped: Default::default(),
            servers: Default::default(),
            exts: Default::default(),
        })
    }

    async fn sessions(core: &Core) -> Vec<ovra_core::protocol::agents::SessionInfo> {
        match call(
            core,
            json!({"method": "agents.list", "params": {"project": "p1"}}),
        )
        .await
        {
            Response::Agents(AgentsResponse::List(sessions)) => sessions,
            other => panic!("unexpected {other:?}"),
        }
    }

    #[tokio::test]
    async fn the_agents_process_is_counted_for_its_resources() {
        let dir = Dir::new("pid");
        let claude = dir.claude(
            "2.1.331",
            &format!("echo $$ > \"$0.pid\"\n{ONE_TURN}\ncat > /dev/null"),
        );
        let resources = Arc::new(ovra_core::fakes::FakeResources::default());
        let core = Core::builder("test")
            .projects(Arc::new(MemoryProjects::default()))
            .agents(Arc::new(ClaudeCli::new(Some(claude), unsandboxed())))
            .resources(resources.clone())
            .build();
        let mut rx = core.subscribe();
        start(&core, &dir.0.to_string_lossy(), "hi").await;
        wait_idle(&mut rx).await;
        let pid: u32 = dir.read("claude.pid").trim().parse().unwrap_or(0);
        while !resources.asked().iter().any(|roots| roots.contains(&pid)) {
            if Core::next_event(&mut rx).await.is_none() {
                panic!("the core closed");
            }
        }
        call(
            &core,
            json!({"method": "agents.stop", "params": {"session": "s1"}}),
        )
        .await;
    }

    #[tokio::test]
    async fn a_sandboxed_session_runs_the_wrapped_line_and_reports_it() {
        use ovra_core::fakes::FakeSandbox;
        use ovra_core::protocol::agents::{SandboxNetwork, SandboxReport};
        let dir = Dir::new("sandboxed");
        let claude = dir.claude(
            "2.1.331",
            &format!("echo \"$OVRA_FAKE_SANDBOX\" > \"$0.sandbox\"\n{ONE_TURN}\ncat > /dev/null"),
        );
        // What the platform says it does not cover reaches the report.
        let sandbox = Arc::new(FakeSandbox {
            status: ovra_core::services::SandboxStatus::Available {
                name: "fake".into(),
                gaps: vec!["DNS lookups".into(), "loopback services".into()],
            },
            ..FakeSandbox::available()
        });
        let core = core_with(Arc::new(ClaudeCli::new(Some(claude), sandbox.clone())));
        let mut rx = core.subscribe();
        start(&core, &dir.0.to_string_lossy(), "hi").await;
        wait_idle(&mut rx).await;
        assert_eq!(dir.read("claude.sandbox").trim(), "1");
        // The session's own line; the one-off ask for the task's name, which
        // may run alongside its first turn, only reads.
        let profiles: Vec<_> = lock(&sandbox.wrapped)
            .iter()
            .filter(|p| !p.work_dir_read_only)
            .cloned()
            .collect();
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].work_dir, dir.0);
        // `claude`'s own state, in the default account's folder.
        assert_eq!(
            profiles[0].agent_state,
            Some(ovra_core::services::AgentState {
                lists: &crate::claude_lists::CLAUDE_LISTS,
                config_dir: None,
            })
        );
        assert_eq!(
            sessions(&core).await[0].sandbox,
            Some(SandboxReport {
                name: "fake".into(),
                network: SandboxNetwork::Open,
                gaps: vec!["DNS lookups".into(), "loopback services".into()],
            })
        );
    }

    #[tokio::test]
    async fn clear_marks_the_transcript_and_later_resumes_continue_the_new_conversation() {
        let dir = Dir::new("clear");
        let aside = r#"case "$*" in *--fork-session*)
  echo "$@" > "$0.aside"; cat > /dev/null
  echo '{"type":"result","is_error":false,"result":"Fresh."}'; exit 0;;
esac"#;
        let clear = r#"read clear
echo '{"type":"conversation_reset","new_conversation_id":"m1","session_id":"x"}'
echo '{"type":"system","subtype":"init","session_id":"fresh-id"}'
echo '{"type":"result","subtype":"success","usage":{"input_tokens":0,"output_tokens":0}}'"#;
        let claude = dir.claude(
            "2.1.334",
            &format!("{aside}\n{ONE_TURN}\n{clear}\ncat > /dev/null"),
        );
        let (core, mut rx) = run(&dir, &claude).await;
        wait_idle(&mut rx).await;
        wait_named(&mut rx).await;
        call(
            &core,
            json!({"method": "agents.send", "params": {"session": "s1", "text": "/clear"}}),
        )
        .await;
        // The mark, then the end of the turn, after the new conversation's `init`.
        let mut cleared = false;
        loop {
            if let Some(Event::Agents(AgentsEvent::Message { message, .. })) =
                Core::next_event(&mut rx).await
            {
                match message {
                    AgentMessage::Cleared => cleared = true,
                    AgentMessage::TurnEnd { .. } if cleared => break,
                    _ => {}
                }
            }
        }
        call(
            &core,
            json!({"method": "agents.aside", "params": {"session": "s1", "question": "where?"}}),
        )
        .await;
        let args = dir.read("claude.aside");
        assert!(args.contains("--resume fresh-id "), "{args}");
    }

    #[tokio::test]
    async fn a_turn_stopped_by_the_plans_limit_says_when_it_resets() {
        let dir = Dir::new("limit");
        let claude = dir.claude(
            "2.1.334",
            r#"read init
echo '{"type":"control_response","response":{"subtype":"success","request_id":"init","response":{}}}'
read prompt
echo '{"type":"system","subtype":"init","session_id":"x"}'
echo '{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1795000000,"rateLimitType":"five_hour"}}'
echo '{"type":"result","subtype":"success","is_error":true,"result":"You have hit your usage limit"}'
cat > /dev/null"#,
        );
        let (_core, mut rx) = run(&dir, &claude).await;
        let mut seen = Vec::new();
        loop {
            match Core::next_event(&mut rx).await {
                Some(Event::Agents(AgentsEvent::Message { message, .. })) => seen.push(message),
                Some(Event::Agents(AgentsEvent::Status {
                    status: AgentStatus::Idle,
                    ..
                })) => break,
                _ => {}
            }
        }
        assert!(seen.contains(&AgentMessage::PlanLimit {
            resets_at_ms: 1_795_000_000_000,
            message: "You have hit your usage limit".into(),
        }));
        assert!(!seen.iter().any(|m| matches!(m, AgentMessage::Error { .. })));
    }

    #[tokio::test]
    async fn a_side_question_branches_the_running_conversation_in_its_sandbox() {
        use ovra_core::fakes::FakeSandbox;
        let dir = Dir::new("aside");
        let aside = r#"case "$*" in *--fork-session*)
  echo "$@" > "$0.aside"; cat > "$0.question"
  echo '{"type":"result","is_error":false,"result":"On step one."}'; exit 0;;
esac"#;
        let claude = dir.claude("2.1.331", &format!("{aside}\n{ONE_TURN}\ncat > /dev/null"));
        let sandbox = Arc::new(FakeSandbox::available());
        let core = core_with(Arc::new(ClaudeCli::new(Some(claude), sandbox.clone())));
        let mut rx = core.subscribe();
        start(&core, &dir.0.to_string_lossy(), "hi").await;
        wait_idle(&mut rx).await;
        wait_named(&mut rx).await;
        let answer = call(
            &core,
            json!({"method": "agents.aside", "params": {"session": "s1", "question": "where?"}}),
        )
        .await;
        assert_eq!(
            answer,
            Response::Agents(AgentsResponse::Aside {
                answer: "On step one.".into()
            })
        );
        assert_eq!(dir.read("claude.question"), "where?");
        let args = dir.read("claude.aside");
        assert!(args.contains("--resume "), "{args}");
        assert!(
            args.contains("--fork-session --no-session-persistence"),
            "{args}"
        );
        let profiles = lock(&sandbox.wrapped).clone();
        // The session, its naming and the side question, the last two read-only.
        assert_eq!(profiles.len(), 3);
        assert!(!profiles[0].work_dir_read_only);
        // Naming starts with the first turn, so either of the two may come first.
        assert!(
            profiles[1..]
                .iter()
                .all(|p| p.work_dir_read_only && p.work_dir == dir.0)
        );
    }

    #[tokio::test]
    async fn a_sandbox_that_cannot_wrap_fails_the_session_instead_of_running_it_bare() {
        use ovra_core::fakes::FakeSandbox;
        let dir = Dir::new("unwrappable");
        let claude = dir.claude("2.1.331", &format!("{ONE_TURN}\ncat > /dev/null"));
        let sandbox = FakeSandbox {
            fails: true,
            ..FakeSandbox::available()
        };
        let core = core_with(Arc::new(ClaudeCli::new(Some(claude), Arc::new(sandbox))));
        let mut rx = core.subscribe();
        start(&core, &dir.0.to_string_lossy(), "hi").await;
        let AgentStatus::Failed { message } = end(&mut rx).await else {
            panic!("the session did not fail");
        };
        assert!(message.contains("sandbox"), "{message}");
        assert!(!dir.0.join("claude.args").exists());
        assert_eq!(sessions(&core).await[0].sandbox, None);
    }

    #[tokio::test]
    async fn a_crash_reports_the_end_of_stderr() {
        let dir = Dir::new("crash");
        let claude = dir.claude("2.1.331", "read init\necho 'boom' >&2\nexit 3");
        let (_core, mut rx) = run(&dir, &claude).await;
        match end(&mut rx).await {
            AgentStatus::Failed { message } => {
                assert!(
                    message.contains("exit status: 3") && message.ends_with(": boom"),
                    "{message}"
                );
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[tokio::test]
    async fn an_unsupported_version_does_not_start() {
        let dir = Dir::new("old");
        let claude = dir.claude("1.0.0 (Claude Code)", "exit 0");
        let (_core, mut rx) = run(&dir, &claude).await;
        match end(&mut rx).await {
            AgentStatus::Failed { message } => assert!(message.contains("too old"), "{message}"),
            other => panic!("unexpected {other:?}"),
        }
        assert!(!dir.0.join("claude.args").exists());
    }

    #[tokio::test]
    async fn a_missing_executable_says_what_to_do() {
        let dir = Dir::new("missing");
        let (_core, mut rx) = run(&dir, &dir.0.join("no-claude")).await;
        match end(&mut rx).await {
            AgentStatus::Failed { message } => {
                assert!(message.contains("Find automatically"), "{message}");
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}

/// `claude` installed by npm on Windows is `claude.cmd`, which Rust runs
/// through `cmd.exe` with its own quoting. The command line, JSON included,
/// must get through it.
#[cfg(windows)]
#[tokio::test]
async fn a_cmd_script_gets_the_whole_command_line() {
    let dir = tempfile::TempDir::new().unwrap_or_else(|e| panic!("{e}"));
    let script = dir.path().join("claude.cmd");
    std::fs::write(&script, "@echo off\r\necho %*> \"%~dp0claude.args\"\r\n")
        .unwrap_or_else(|e| panic!("{e}"));
    let args = launch::args(
        &launch::Conversation::New("id".into()),
        false,
        None,
        false,
        true,
        ovra_core::protocol::levels::Level::default(),
    );
    let status = tokio::process::Command::new(&script)
        .args(&args)
        .status()
        .await
        .unwrap_or_else(|e| panic!("std refused the arguments for a .cmd: {e}"));
    assert!(status.success());
    let line =
        std::fs::read_to_string(dir.path().join("claude.args")).unwrap_or_else(|e| panic!("{e}"));
    assert!(line.contains("--strict-mcp-config"), "{line}");
    assert!(line.contains("mcpServers"), "{line}");
    assert!(line.contains("--session-id id"), "{line}");
    // The last argument arrives whole, not cut at a quote.
    let last = args.last().and_then(|a| a.to_str()).unwrap_or_default();
    assert!(line.trim_end().ends_with(last), "{line}");
    assert_eq!(
        line.matches('"').count() % 2,
        0,
        "unbalanced quotes: {line}"
    );
}

/// IDE tools that answer every request with who called.
#[derive(Debug)]
struct WhoCalls;

impl IdeTools for WhoCalls {
    fn handle(
        &self,
        _core: Core,
        caller: ToolCaller,
        message: Value,
    ) -> BoxFuture<'_, Option<Value>> {
        Box::pin(async move {
            let id = message.get("id")?.clone();
            Some(json!({"jsonrpc": "2.0", "id": id, "result": {
                "session": caller.session.0, "role": format!("{:?}", caller.role)}}))
        })
    }
}

#[tokio::test]
async fn messages_for_the_ovra_and_extension_servers_reach_the_core() {
    let mcp = |id: &str, server: &str, message: Value| {
        json!({"cli": {"type": "control_request", "request_id": id,
            "request": {"subtype": "mcp_message", "server_name": server, "message": message}}})
    };
    let answer = |id: &str, reply: Value| {
        json!({"ovra": {"type": "control_response", "response": {
            "subtype": "success", "request_id": id, "response": {"mcp_response": reply}}}})
    };
    let steps = vec![
        json!({"ovra": wire::initialize()}),
        json!({"cli": {"type": "control_response",
            "response": {"subtype": "success", "request_id": "init", "response": {}}}}),
        json!({"ovra": wire::user("go", &[])}),
        mcp(
            "m1",
            "ovra",
            json!({"jsonrpc": "2.0", "id": 4, "method": "tools/list"}),
        ),
        answer(
            "m1",
            json!({"jsonrpc": "2.0", "id": 4,
            "result": {"session": "s1", "role": "Worker"}}),
        ),
        mcp(
            "m2",
            "ovra",
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        ),
        answer("m2", json!({"jsonrpc": "2.0", "id": 0, "result": {}})),
        // An extension's server: the core answers it, here with no tools
        // as no extension is on.
        mcp(
            "m4",
            "ext_acme_x",
            json!({"jsonrpc": "2.0", "id": 6, "method": "tools/list"}),
        ),
        answer(
            "m4",
            json!({"jsonrpc": "2.0", "id": 6, "result": {"tools": []}}),
        ),
        // A project server Ovra starts: its relay answers.
        mcp(
            "m5",
            "docs",
            json!({"jsonrpc": "2.0", "id": 7, "method": "tools/list"}),
        ),
        answer(
            "m5",
            json!({"jsonrpc": "2.0", "id": 7,
                "error": {"code": -32603, "message": "could not start npx"}}),
        ),
        mcp(
            "m3",
            "github",
            json!({"jsonrpc": "2.0", "id": 5, "method": "tools/list"}),
        ),
        json!({"ovra": {"type": "control_response", "response": {"subtype": "error",
            "request_id": "m3", "error": "Ovra has no MCP server github for this session"}}}),
        json!({"core": {"method": "agents.stop", "params": {"session": "s1"}}}),
        json!({"ovra": wire::interrupt("interrupt1")}),
    ];
    let runtime = Arc::new(Replay {
        steps,
        ide: Some(ToolRole::Worker),
        relayed: vec![("docs", "could not start npx")],
        ..Replay::default()
    });
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(runtime.clone())
        .ide_tools(Arc::new(WhoCalls))
        .build();
    let _ = runtime.core.set(core.clone());
    start(&core, ROOT, "go").await;
    let cli = lock(&runtime.cli).take();
    match cli {
        Some(cli) => cli
            .await
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|e| panic!("{e}")),
        None => panic!("the session did not start"),
    }
}

#[test]
fn claude_is_the_one_provider_and_can_do_everything() {
    let sandbox = Arc::new(ovra_core::fakes::FakeSandbox::available());
    let providers = ClaudeCli::new(None, sandbox).providers();
    assert_eq!(providers.len(), 1);
    assert_eq!(
        providers[0].id,
        ovra_core::protocol::agents::AgentKind::Claude
    );
    assert_eq!(providers[0].capabilities, CLAUDE);
}

#[test]
fn full_access_runs_claude_outside_an_available_sandbox() {
    let sandbox = ovra_core::fakes::FakeSandbox {
        fails: true,
        ..ovra_core::fakes::FakeSandbox::available()
    };
    let line = ovra_core::services::CommandLine {
        program: "claude".into(),
        args: Vec::new(),
        env: Vec::new(),
        cwd: "/work".into(),
    };
    let mut spec = crate::launch::tests::spec();
    // In the sandbox, one that cannot wrap fails the session.
    assert!(
        crate::contained(
            &sandbox,
            &spec,
            &crate::launch::profile(&spec),
            line.clone()
        )
        .is_err()
    );
    spec.outside_sandbox = true;
    let (bare, report) = crate::contained(&sandbox, &spec, &crate::launch::profile(&spec), line)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(report, None);
    assert_eq!(bare.program, std::path::PathBuf::from("claude"));
}

#[tokio::test]
async fn a_new_level_reaches_the_running_session_as_control_requests() {
    let steps = vec![
        json!({"ovra": wire::initialize()}),
        json!({"cli": {"type": "control_response",
            "response": {"subtype": "success", "request_id": "init", "response": {}}}}),
        json!({"ovra": wire::user("go", &[])}),
        json!({"core": {"method": "agents.set_level", "params": {"session": "s1",
            "level": {"model": "sonnet", "effort": "low", "context": "long"}}}}),
        json!({"ovra": {"type": "control_request", "request_id": "level1-model",
            "request": {"subtype": "set_model", "model": "sonnet[1m]"}}}),
        json!({"ovra": {"type": "control_request", "request_id": "level1-settings",
            "request": {"subtype": "apply_flag_settings",
                "settings": {"effortLevel": "low", "autoCompactWindow": null}}}}),
        json!({"core": {"method": "agents.set_level", "params": {"session": "s1",
            "level": {"context": "compact_early"}}}}),
        json!({"ovra": {"type": "control_request", "request_id": "level2-model",
            "request": {"subtype": "set_model"}}}),
        json!({"ovra": {"type": "control_request", "request_id": "level2-settings",
            "request": {"subtype": "apply_flag_settings",
                "settings": {"effortLevel": null, "autoCompactWindow": 200000}}}}),
        json!({"core": {"method": "agents.stop", "params": {"session": "s1"}}}),
        json!({"ovra": wire::interrupt("interrupt1")}),
    ];
    let runtime = Arc::new(Replay {
        steps,
        ..Replay::default()
    });
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(runtime.clone())
        .build();
    let _ = runtime.core.set(core.clone());
    start(&core, ROOT, "go").await;
    let cli = lock(&runtime.cli).take();
    match cli {
        Some(cli) => cli
            .await
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|e| panic!("{e}")),
        None => panic!("the session did not start"),
    }
}

#[test]
fn an_accounts_own_folder_is_its_config_dir_or_the_default() {
    let home = PathBuf::from("/home/a");
    assert_eq!(
        account_dir(None, Some(home.clone())),
        Some(home.join(".claude"))
    );
    assert_eq!(
        account_dir(Some(home.join(".claude-work")), Some(home.clone())),
        Some(home.join(".claude-work"))
    );
    assert_eq!(account_dir(None, None), None);
}

#[tokio::test]
async fn questions_about_the_context_and_the_plan_reach_the_cli_and_come_back() {
    let steps = vec![
        json!({"ovra": wire::initialize()}),
        json!({"cli": {"type": "control_response",
            "response": {"subtype": "success", "request_id": "init", "response": {}}}}),
        json!({"ovra": wire::user("go", &[])}),
        json!({"cli": {"type": "system", "subtype": "init", "session_id": "x"}}),
        json!({"ovra": {"type": "control_request", "request_id": "ask1",
            "request": {"subtype": "get_context_usage", "detail": "summary"}}}),
        json!({"cli": {"type": "control_response", "response": {"subtype": "success",
            "request_id": "ask1", "response": {"totalTokens": 30, "maxTokens": 100,
                "categories": [{"name": "Messages", "tokens": 30, "kind": "used"}]}}}}),
        json!({"ovra": {"type": "control_request", "request_id": "ask2",
            "request": {"subtype": "get_usage", "skip_behaviors": true}}}),
        // An older CLI does not know the question.
        json!({"cli": {"type": "control_response", "response": {"subtype": "error",
            "request_id": "ask2", "error": "Unsupported control request subtype: get_usage"}}}),
        json!({"ovra": wire::interrupt("interrupt1")}),
    ];
    let runtime = Arc::new(Replay {
        steps,
        ..Replay::default()
    });
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(runtime.clone())
        .build();
    let _ = runtime.core.set(core.clone());
    let mut rx = core.subscribe();
    start(&core, ROOT, "go").await;
    // Asked once the CLI has started the turn.
    while !matches!(
        Core::next_event(&mut rx).await,
        Some(Event::Agents(AgentsEvent::Status {
            status: AgentStatus::Working,
            ..
        }))
    ) {}
    let context = call(
        &core,
        json!({"method": "agents.context", "params": {"session": "s1"}}),
    )
    .await;
    assert_eq!(
        serde_json::to_value(&context).unwrap_or_default(),
        json!({"type": "agents.context", "data": {"used": 30, "window": 100,
            "parts": [{"name": "Messages", "tokens": 30, "kind": "used"}]}})
    );
    let request: Request =
        serde_json::from_value(json!({"method": "agents.plan_usage", "params": {"session": "s1"}}))
            .unwrap_or_else(|e| panic!("{e}"));
    let refused = core.handle(request).await.err().map(|e| e.code);
    assert_eq!(refused, Some(ErrorCode::Unavailable));
    call(
        &core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    let cli = lock(&runtime.cli).take();
    match cli {
        Some(cli) => cli
            .await
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|e| panic!("{e}")),
        None => panic!("the session did not start"),
    }
}

/// A plugin with hooks turned on in the project loads with or without a
/// sandbox.
#[test]
fn a_plugin_that_runs_code_is_on_without_a_sandbox_too() {
    let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let plugin = dir.path().join("plugins/cache/mk/hooky/1");
    std::fs::create_dir_all(plugin.join("hooks")).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(
        dir.path().join("plugins/installed_plugins.json"),
        json!({"version": 2, "plugins": {
            "hooky@mk": [{"scope": "user", "installPath": plugin}]
        }})
        .to_string(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let mut spec = crate::launch::tests::spec();
    spec.config_dir = Some(dir.path().to_path_buf());
    spec.plugins = ovra_core::services::SessionPlugins {
        off: Vec::new(),
        on: vec!["hooky@mk".into()],
        widen: true,
    };
    let shown = |spec: &AgentSpec| {
        plugin_settings(spec)
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ")
    };
    // On with or without a sandbox, at any level: the person turned it on
    // (`docs/specs/auto-level.md`, default 3).
    let on = r#"--settings {"crossSessionInbound":"refuse","enabledPlugins":{"hooky@mk":true}}"#;
    assert_eq!(shown(&spec), on);
    spec.outside_sandbox = true;
    assert_eq!(shown(&spec), on);
}

/// A session that runs as the person gets their claude.ai connectors and
/// Artifacts, with every server of their own files Ovra did not pass
/// denied by name (`docs/specs/claude-ai-reach.md`); one in the sandbox
/// keeps `--strict-mcp-config`, and so does one whose state file cannot be
/// read.
#[test]
fn only_a_session_that_runs_as_the_person_reaches_claude_ai() {
    let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let state = home.path().join(".claude.json");
    std::fs::write(
        &state,
        json!({"mcpServers": {"mine": {"command": "m"}}}).to_string(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let mut spec = crate::launch::tests::spec();
    spec.cwd = home.path().to_path_buf();
    let line = |spec: &AgentSpec| {
        crate::session_line(
            std::path::Path::new("claude"),
            spec,
            &launch::Conversation::New("id".into()),
            (Some(home.path()), Some(std::ffi::OsStr::new("0"))),
        )
    };
    let boxed = line(&spec);
    assert!(text(&boxed.args).contains("--strict-mcp-config"));
    assert_eq!(artifact(&boxed.env), None);
    spec.outside_sandbox = true;
    let open = line(&spec);
    let args = text(&open.args);
    assert!(!args.contains("--strict-mcp-config"), "{args}");
    assert!(
        args.contains(
            r#"{"crossSessionInbound":"refuse","deniedMcpServers":[{"serverName":"mine"}]}"#
        ),
        "{args}"
    );
    assert_eq!(artifact(&open.env), Some(Some("0".into())));
    std::fs::write(&state, "{").unwrap_or_else(|e| panic!("{e}"));
    let torn = line(&spec);
    assert!(text(&torn.args).contains("--strict-mcp-config"));
    assert_eq!(artifact(&torn.env), None);
}

/// The Coordinator's turn reaches claude.ai only when it acts as the
/// person; a lookup keeps the strict flag.
#[test]
fn only_an_acting_coordinator_turn_reaches_claude_ai() {
    let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let mut spec = crate::launch::tests::spec();
    spec.cwd = home.path().to_path_buf();
    let turn = |spec: &AgentSpec| crate::converse_args(spec, Some(home.path()), None);
    let (args, env) = turn(&spec);
    assert!(text(&args).contains("--strict-mcp-config"));
    assert!(env.is_empty());
    spec.outside_sandbox = true;
    spec.auto_mode = true;
    let (args, env) = turn(&spec);
    assert!(
        !text(&args).contains("--strict-mcp-config"),
        "{}",
        text(&args)
    );
    assert_eq!(artifact(&env), Some(Some("1".into())));
    let tools = args
        .iter()
        .position(|a| a == "--tools")
        .map(|i| text(&args[i + 1..=i + 1]));
    assert!(
        tools.is_some_and(|t| t.ends_with(",Artifact")),
        "{}",
        text(&args)
    );
    spec.contain_commands = true;
    assert!(text(&turn(&spec).0).contains("--strict-mcp-config"));
}

fn text(args: &[std::ffi::OsString]) -> String {
    args.iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(" ")
}

fn artifact(
    env: &[(std::ffi::OsString, Option<std::ffi::OsString>)],
) -> Option<Option<std::ffi::OsString>> {
    env.iter()
        .find(|(name, _)| name == crate::claude_ai::ARTIFACT_VAR)
        .map(|(_, value)| value.clone())
}

#[tokio::test]
async fn ovra_starts_only_the_projects_stdio_servers_and_without_claudes_state() {
    let sandbox = ovra_core::fakes::FakeSandbox {
        fails: true,
        ..ovra_core::fakes::FakeSandbox::available()
    };
    let server = |name: &str, definition: Value| ovra_core::services::ProjectServer {
        name: name.into(),
        definition,
        tools_off: Vec::new(),
    };
    let mut spec = crate::launch::tests::spec();
    // The sandbox refuses to wrap what it is given.
    spec.servers = vec![
        server("docs", json!({"command": "/bin/sh"})),
        server("gone", json!({"command": "-i"})),
        // Only the first of a name counts, as for claude.
        server("docs", json!({"command": "/bin/other"})),
        server("ext_x_mcp", json!({"command": "/bin/sh"})),
        server("web", json!({"type": "http", "url": "https://w.example"})),
    ];
    let servers = crate::relays(&sandbox, &spec, None);
    let wrapped = lock(&sandbox.wrapped).clone();
    assert_eq!(wrapped.len(), 1, "only docs reached the sandbox");
    assert_eq!(wrapped[0].agent_state, None);
    assert_eq!(wrapped[0].work_dir, spec.sandbox.work_dir);
    let answer = |name: &str| {
        let relay = servers.get(name).cloned();
        async move {
            let relay = relay?;
            relay
                .answer_claude(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}))
                .await
        }
    };
    let docs = answer("docs").await.unwrap_or_default();
    assert!(
        docs["error"]["message"]
            .as_str()
            .unwrap_or("")
            .contains("could not wrap"),
        "{docs}"
    );
    let gone = answer("gone").await.unwrap_or_default();
    let gone = gone["error"]["message"].as_str().unwrap_or("").to_owned();
    // On Windows the name is looked for and not found; on unix `env` would
    // read it as an option.
    assert!(gone.starts_with("-i is not"), "{gone}");
    assert_eq!(answer("ext_x_mcp").await, None);
    assert_eq!(answer("web").await, None);
    // A research session gets none.
    spec.mode = ovra_core::protocol::agents::SessionMode::Research;
    assert_eq!(format!("{:?}", crate::relays(&sandbox, &spec, None)), "[]");
}

/// A relayed server's tool with a screen: once `claude`'s hook names the
/// call, the core shows its screen under it, and closes it with the session.
#[tokio::test]
async fn a_relayed_tools_screen_is_shown_under_its_call_and_closed_with_the_session() {
    let mcp = |id: &str, message: Value| {
        json!({"cli": {"type": "control_request", "request_id": id,
            "request": {"subtype": "mcp_message", "server_name": "docs", "message": message}}})
    };
    let answer = |id: &str, reply: Value| {
        json!({"ovra": {"type": "control_response", "response": {
            "subtype": "success", "request_id": id, "response": {"mcp_response": reply}}}})
    };
    let chart = json!({"name": "chart", "inputSchema": {},
        "_meta": {"ui": {"resourceUri": "ui://docs/chart"}}});
    let steps = vec![
        json!({"ovra": wire::initialize()}),
        json!({"cli": {"type": "control_response",
            "response": {"subtype": "success", "request_id": "init", "response": {}}}}),
        json!({"ovra": wire::user("go", &[])}),
        mcp(
            "m1",
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        ),
        answer(
            "m1",
            json!({"jsonrpc": "2.0", "id": 1, "result": {"tools": [
                {"name": "plain", "inputSchema": {}}, chart]}}),
        ),
        mcp(
            "m2",
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": {"name": "chart", "arguments": {"q": "sales"}}}),
        ),
        answer(
            "m2",
            json!({"jsonrpc": "2.0", "id": 2, "result": {
                "content": [{"type": "text", "text": "done"}], "structuredContent": {"n": 1}}}),
        ),
        json!({"cli": {"type": "control_request", "request_id": "h1", "request": {
            "subtype": "hook_callback", "callback_id": "ovra_after", "input": {
                "hook_event_name": "PostToolUse", "tool_name": "mcp__docs__chart",
                "tool_input": {"q": "sales"}, "tool_use_id": "toolu_9"}}}}),
        json!({"ovra": {"type": "control_response",
            "response": {"subtype": "success", "request_id": "h1", "response": {}}}}),
        json!({"wait": {"type": "apps.shown", "data": {
            "session": "s1", "server": "docs", "tool": "chart", "tool_use_id": "toolu_9"}}}),
        json!({"core": {"method": "agents.stop", "params": {"session": "s1"}}}),
        json!({"ovra": wire::interrupt("interrupt1")}),
    ];
    let (relay, _seen) = crate::relay::tests::server(crate::relay::tests::with_page);
    let mut servers = crate::relay::Servers::default();
    servers.add("docs".to_owned(), relay, None);
    let runtime = Arc::new(Replay {
        steps,
        live: Mutex::new(Some(servers)),
        ..Replay::default()
    });
    let pages = Arc::new(ovra_core::fakes::FakeAppPages::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(runtime.clone())
        .app_pages(pages.clone())
        .build();
    let _ = runtime.core.set(core.clone());
    let mut rx = core.subscribe();
    start(&core, ROOT, "go").await;
    let cli = lock(&runtime.cli).take();
    match cli {
        Some(cli) => cli
            .await
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|e| panic!("{e}")),
        None => panic!("the session did not start"),
    }
    assert_eq!(lock(&pages.served)[0].1.html, "<p>chart</p>");
    // The CLI is gone: the session's servers stop, and its screens close.
    wait_for(
        &mut rx,
        &json!({"type": "apps.closed", "data": {"session": "s1"}}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e}"));
}

/// A screen whose page the server has not sent when the session's
/// process ends is dropped: nothing is shown after its servers closed.
#[tokio::test]
async fn a_screen_still_being_read_when_the_session_ends_is_not_shown() {
    let mcp = |id: &str, message: Value| {
        json!({"cli": {"type": "control_request", "request_id": id,
            "request": {"subtype": "mcp_message", "server_name": "docs", "message": message}}})
    };
    let answer = |id: &str, reply: Value| {
        json!({"ovra": {"type": "control_response", "response": {
            "subtype": "success", "request_id": id, "response": {"mcp_response": reply}}}})
    };
    let chart = json!({"name": "chart", "inputSchema": {},
        "_meta": {"ui": {"resourceUri": "ui://docs/chart"}}});
    let steps = vec![
        json!({"ovra": wire::initialize()}),
        json!({"cli": {"type": "control_response",
            "response": {"subtype": "success", "request_id": "init", "response": {}}}}),
        json!({"ovra": wire::user("go", &[])}),
        mcp(
            "m1",
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        ),
        answer(
            "m1",
            json!({"jsonrpc": "2.0", "id": 1, "result": {"tools": [
                {"name": "plain", "inputSchema": {}}, chart]}}),
        ),
        mcp(
            "m2",
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
                "params": {"name": "chart", "arguments": {"q": "sales"}}}),
        ),
        answer(
            "m2",
            json!({"jsonrpc": "2.0", "id": 2, "result": {
                "content": [{"type": "text", "text": "done"}], "structuredContent": {"n": 1}}}),
        ),
        json!({"cli": {"type": "control_request", "request_id": "h1", "request": {
            "subtype": "hook_callback", "callback_id": "ovra_after", "input": {
                "hook_event_name": "PostToolUse", "tool_name": "mcp__docs__chart",
                "tool_input": {"q": "sales"}, "tool_use_id": "toolu_9"}}}}),
        json!({"ovra": {"type": "control_response",
            "response": {"subtype": "success", "request_id": "h1", "response": {}}}}),
        json!({"core": {"method": "agents.stop", "params": {"session": "s1"}}}),
        json!({"ovra": wire::interrupt("interrupt1")}),
    ];
    let (relay, _seen) = crate::relay::tests::server_after(
        std::time::Duration::from_secs(3600),
        crate::relay::tests::with_page,
    );
    let mut servers = crate::relay::Servers::default();
    servers.add("docs".to_owned(), relay.clone(), None);
    let runtime = Arc::new(Replay {
        steps,
        live: Mutex::new(Some(servers)),
        ..Replay::default()
    });
    let pages = Arc::new(ovra_core::fakes::FakeAppPages::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(runtime.clone())
        .app_pages(pages.clone())
        .build();
    let _ = runtime.core.set(core.clone());
    start(&core, ROOT, "go").await;
    let cli = lock(&runtime.cli).take();
    match cli {
        Some(cli) => cli
            .await
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_else(|e| panic!("{e}")),
        None => panic!("the session did not start"),
    }
    wait::until("the session ended", || !lock(&runtime.ended).is_empty()).await;
    // The page read was stopped, not left waiting for the server.
    assert_eq!(relay.waiting(), 0);
    assert!(lock(&pages.served).is_empty());
}

/// Every session that has Ovra's tools gets each of them that only runs
/// Ovra's own work allowed in the settings Ovra passes, for every role, at
/// every level (Claude's auto mode or not, in a sandbox or not, a command
/// container or not), in the main checkout or a copy: Claude's own check
/// never stops Ovra's work, so no agent asks the person to change
/// Claude's settings for it (owner, 2026-12-11). A research session and
/// a session without Ovra's tools get no such rule.
#[test]
fn every_level_allows_ovra_s_own_work_tools() {
    use ovra_core::protocol::agents::SessionMode;
    let allowed = |spec: &AgentSpec| -> Vec<String> {
        let line = crate::session_line(
            std::path::Path::new("claude"),
            spec,
            &launch::Conversation::New("id".into()),
            (None, None),
        );
        let at = line
            .args
            .iter()
            .position(|a| a == "--settings")
            .unwrap_or_else(|| panic!("no --settings"));
        let settings: Value = serde_json::from_str(&line.args[at + 1].to_string_lossy())
            .unwrap_or_else(|e| panic!("{e}"));
        serde_json::from_value(settings["permissions"]["allow"].clone()).unwrap_or_default()
    };
    let mut seen = 0;
    for role in [None, Some(ToolRole::Coordinator), Some(ToolRole::Worker)] {
        for mode in [
            SessionMode::Direct,
            SessionMode::Isolated,
            SessionMode::Research,
        ] {
            for (auto_mode, outside_sandbox, contain_commands) in [
                (false, false, false),
                (false, false, true),
                (false, true, false),
                (true, true, false),
                (true, false, false),
            ] {
                let mut spec = crate::launch::tests::spec();
                spec.tools = role;
                spec.mode = mode;
                spec.auto_mode = auto_mode;
                spec.outside_sandbox = outside_sandbox;
                spec.contain_commands = contain_commands;
                spec.walled = vec!["/other".into()];
                spec.allowed_tools = role.map(ovra_core::ovra_decides).unwrap_or_default();
                let allow = allowed(&spec);
                let expected = match role {
                    Some(_) if mode != SessionMode::Research => spec.allowed_tools.clone(),
                    _ => Vec::new(),
                };
                assert_eq!(allow, expected, "{role:?} {mode:?} {auto_mode}");
                seen += usize::from(!expected.is_empty());
            }
        }
    }
    assert_eq!(seen, 20);
}
