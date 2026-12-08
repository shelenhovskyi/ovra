//! Agents' scripts calling Ovra's tools (`code`, `agents::from_code`,
//! `docs/specs/code-mode.md`): each call is decided as the agent's own
//! call and recorded; what comes back is cleaned of secrets and cut.

use std::sync::Mutex;

use super::*;
use crate::agents::{AgentHost, ToolRequest};
use crate::fakes::{FakeCodeRunner, MemoryAudit, MemorySecrets};
use crate::protocol::agents::SessionId;
use crate::protocol::audit::{AuditEvent, DecidedBy};
use crate::protocol::projects::ProjectId;
use crate::protocol::secrets::{SecretInfo, SecretValue};
use crate::services::{AuditLog, BoxFuture, CodeHost, Secrets, ToolCaller, ToolRole};

/// Answers every call with `{"tool": name, "got": arguments}`, or fails
/// `db_query` and a call with `"fail": true`; records the calls.
#[derive(Default)]
struct Host {
    calls: Mutex<Vec<String>>,
}

impl CodeHost for Host {
    fn call<'a>(
        &'a self,
        name: &'a str,
        arguments: serde_json::Value,
    ) -> BoxFuture<'a, Result<serde_json::Value, String>> {
        self.calls
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(name.to_owned());
        Box::pin(async move {
            match name {
                "db_query" => Err("it broke".to_owned()),
                _ if arguments["fail"] == json!(true) => Err("no such element".to_owned()),
                _ => Ok(json!({"tool": name, "got": arguments})),
            }
        })
    }
}

fn caller() -> ToolCaller {
    ToolCaller {
        session: SessionId("s1".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Worker,
    }
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

struct Fx {
    core: Core,
    log: Arc<MemoryAudit>,
    fs: Arc<MemoryFs>,
    host: Host,
}

impl Fx {
    async fn run(&self, code: &str, functions: &[&str]) -> crate::services::CodeOutcome {
        self.core
            .run_code(&caller(), code, &names(functions), &self.host)
            .await
    }

    /// The tool calls in the activity log: name, allowed, by whom.
    fn logged(&self) -> Vec<(String, bool, DecidedBy)> {
        let mut calls: Vec<_> = self
            .log
            .list(&ProjectId("p1".into()), Default::default(), 20)
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .filter_map(|entry| match entry.event {
                AuditEvent::ToolDecided {
                    tool, allowed, by, ..
                } => Some((tool, allowed, by)),
                _ => None,
            })
            .collect();
        calls.sort_by(|a, b| a.0.cmp(&b.0));
        calls
    }
}

/// A core with one idle part of a task (a worker), planning first when
/// `plan_first`, with `secrets`.
async fn fx_with(plan_first: bool, secrets: Arc<MemorySecrets>) -> Fx {
    let log = Arc::new(MemoryAudit::default());
    let fs = Arc::new(MemoryFs::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(fs.clone())
        .agents(Arc::new(ScriptedAgent::new(vec![vec![]])))
        .code(Arc::new(FakeCodeRunner::default()))
        .audit(log.clone())
        .secrets(secrets)
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    let mut begin = start("build it");
    if plan_first {
        begin["params"]["plan_first"] = json!(true);
    }
    ok(&core, begin).await;
    until(&mut rx, AgentStatus::Idle).await;
    core.sessions()
        .find(&SessionId("s1".into()), |s| {
            let cwd = s.launch().map(|l| l.cwd).unwrap_or_default();
            s.set_launch(crate::agents::Launch {
                cwd,
                tools: Some(ToolRole::Worker),
            });
        })
        .unwrap_or_else(|e| panic!("{e}"));
    Fx {
        core,
        log,
        fs,
        host: Host::default(),
    }
}

async fn fx() -> Fx {
    fx_with(false, Arc::default()).await
}

#[tokio::test]
async fn each_call_reaches_the_host_and_is_logged_as_the_tools_own() {
    let fx = fx().await;
    let outcome = fx
        .run(
            "browser_click {\"ref\": \"e1\"}\nlogs_read {}",
            &["browser_click", "logs_read"],
        )
        .await;
    assert_eq!(outcome.result, Ok(json!({"tool": "logs_read", "got": {}})));
    assert_eq!(
        fx.logged(),
        [
            ("mcp__ovra__browser_click".to_owned(), true, DecidedBy::Role),
            ("mcp__ovra__logs_read".to_owned(), true, DecidedBy::Role),
        ]
    );
}

#[tokio::test]
async fn tools_that_wait_for_the_person_or_end_the_turn_are_not_given_to_code() {
    let fx = fx().await;
    for name in [
        "ask",
        "propose_agreement",
        "push",
        "request_review",
        "request_settings_change",
        "start_task",
        "run_code",
    ] {
        let outcome = fx.run(&format!("{name} {{}}"), &[name]).await;
        assert_eq!(
            outcome.result,
            Err(format!("NameError: name '{name}' is not defined")),
            "{name}"
        );
    }
    assert!(fx.host.calls.lock().is_ok_and(|c| c.is_empty()));
    // What passes without a card at the task's level is the script's too.
    for name in [
        "browser_snapshot",
        "run_long",
        "db_exec",
        "profile_run",
        "term_open",
        "debug_eval",
        "tunnel_open",
    ] {
        assert!(crate::callable_from_code(name), "{name}");
    }
}

/// A host whose every call puts a card to the person, as a tool that asks
/// (a command outside the sandbox, a database change, a tunnel) does.
struct Asking {
    core: Core,
}

impl CodeHost for Asking {
    fn call<'a>(
        &'a self,
        name: &'a str,
        arguments: serde_json::Value,
    ) -> BoxFuture<'a, Result<serde_json::Value, String>> {
        Box::pin(async move {
            let host = AgentHost::new(
                caller().session,
                caller().project,
                self.core.sessions().clone(),
                self.core.sink(),
            );
            let tool = ToolRequest {
                name: format!("mcp__ovra__{name}"),
                input: arguments,
                call: crate::protocol::agents::ToolCall::default(),
                written: None,
            };
            let never = |_: Option<&std::path::Path>, _: Option<&_>| None.into();
            let answer = host.ask_person(&tool, None, None, never).await;
            match answer.decision {
                crate::protocol::permissions::Decision::Allow => Ok(json!("ran")),
                crate::protocol::permissions::Decision::Deny => {
                    Err(answer.message.unwrap_or_default())
                }
            }
        })
    }
}

#[tokio::test]
async fn a_call_from_code_that_would_ask_the_person_is_refused_at_once() {
    let fx = fx().await;
    let mut rx = fx.core.subscribe();
    let host = Asking {
        core: fx.core.clone(),
    };
    let outcome = fx
        .core
        .run_code(&caller(), "db_exec {}", &names(&["db_exec"]), &host)
        .await;
    assert!(
        outcome
            .result
            .as_ref()
            .is_err_and(|e| e.contains("a script cannot wait for")),
        "{:?}",
        outcome.result
    );
    // No card was put to the person.
    while let Ok(event) = rx.try_recv() {
        assert!(
            !matches!(event, Event::Permissions(PermissionsEvent::Requested(_))),
            "{event:?}"
        );
    }
    let logged = fx.logged();
    assert!(
        logged.contains(&("mcp__ovra__db_exec".to_owned(), false, DecidedBy::Role)),
        "{logged:?}"
    );
}

#[tokio::test]
async fn the_agent_s_own_call_still_asks_the_person() {
    let fx = fx().await;
    let mut rx = fx.core.subscribe();
    let host = Asking {
        core: fx.core.clone(),
    };
    // Outside a script the same call waits for the person.
    let mut call = host.call("db_exec", json!({}));
    let polled = futures_poll_once(&mut call).await;
    assert!(polled.is_none(), "{polled:?}");
    let mut asked = false;
    while let Ok(event) = rx.try_recv() {
        asked |= matches!(event, Event::Permissions(PermissionsEvent::Requested(_)));
    }
    assert!(asked);
}

/// Polls `future` once: its answer if it is ready, else `None`.
async fn futures_poll_once<T>(future: &mut BoxFuture<'_, T>) -> Option<T> {
    std::future::poll_fn(|cx| {
        std::task::Poll::Ready(match future.as_mut().poll(cx) {
            std::task::Poll::Ready(value) => Some(value),
            std::task::Poll::Pending => None,
        })
    })
    .await
}

#[tokio::test]
async fn a_coordinator_only_tool_is_refused_and_logged() {
    let fx = fx().await;
    let outcome = fx.run("list_agents {}", &["list_agents"]).await;
    assert!(
        outcome
            .result
            .as_ref()
            .is_err_and(|e| e.contains("only the task's coordinator")),
        "{:?}",
        outcome.result
    );
    assert!(fx.host.calls.lock().is_ok_and(|c| c.is_empty()));
    assert_eq!(
        fx.logged(),
        [("mcp__ovra__list_agents".to_owned(), false, DecidedBy::Role)]
    );
}

#[tokio::test]
async fn a_failed_call_ends_the_script_with_its_error() {
    let fx = fx().await;
    let outcome = fx.run("db_query {}", &["db_query"]).await;
    assert_eq!(outcome.result, Err("ToolError: it broke".to_owned()));
}

#[tokio::test]
async fn a_planning_part_s_script_may_read_but_not_start_a_server() {
    let fx = fx_with(true, Arc::default()).await;
    let functions = ["logs_read", "server_start"];
    assert!(fx.run("logs_read {}", &functions).await.result.is_ok());
    let refused = fx.run("server_start {}", &functions).await.result;
    assert!(
        refused.as_ref().is_err_and(|e| e.contains("Plan first")),
        "{refused:?}"
    );
    assert_eq!(fx.host.calls.lock().map(|c| c.len()).ok(), Some(1));
    assert_eq!(
        fx.logged(),
        [
            ("mcp__ovra__logs_read".to_owned(), true, DecidedBy::Role),
            ("mcp__ovra__server_start".to_owned(), false, DecidedBy::Role),
        ]
    );
}

#[tokio::test]
async fn a_stopped_part_s_script_makes_no_more_calls() {
    let fx = fx().await;
    let mut rx = fx.core.subscribe();
    ok(
        &fx.core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Stopped).await;
    let refused = fx.run("logs_read {}", &["logs_read"]).await.result;
    assert!(
        refused.as_ref().is_err_and(|e| e.contains("stopped")),
        "{refused:?}"
    );
    assert!(fx.host.calls.lock().is_ok_and(|c| c.is_empty()));
}

#[tokio::test]
async fn the_projects_secret_values_never_come_back() {
    let secrets = Arc::new(MemorySecrets::default());
    secrets
        .set(
            &ProjectId("p1".into()),
            SecretInfo {
                simulator: false,
                name: "deploy".into(),
                host: "api.example.com".into(),
                header: "X-Token".into(),
                prefix: String::new(),
                variable: None,
            },
            SecretValue::new("known-value-123"),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let fx = fx_with(false, secrets).await;
    let outcome = fx
        .run(
            "print token known-value-123\nbrowser_type {\"text\": \"known-value-123\"}",
            &["browser_type"],
        )
        .await;
    let all = format!("{:?} {}", outcome.result, outcome.printed);
    assert!(!all.contains("known-value-123"), "{all}");
    assert!(all.contains(crate::audit::REDACTED), "{all}");
}

#[tokio::test]
async fn a_long_result_is_cut() {
    let fx = fx().await;
    let long = "x".repeat(30_000);
    let outcome = fx
        .run(
            &format!("logs_read {{\"text\": \"{long}\"}}"),
            &["logs_read"],
        )
        .await;
    let Ok(serde_json::Value::String(text)) = outcome.result else {
        panic!("{:?}", outcome.result);
    };
    assert!(text.contains("\n[cut: "), "{}", &text[text.len() - 60..]);
    assert!(text.chars().count() < 20_100);
}

#[tokio::test]
async fn a_tool_the_persons_claude_settings_deny_is_not_given_to_code() {
    let fx = fx().await;
    let root = std::path::Path::new(crate::test_path!("/work/a"));
    fx.fs.put(
        root,
        ".claude/settings.json",
        r#"{"permissions": {"deny": ["mcp__ovra__db_query"]}}"#,
    );
    let functions = ["db_query", "logs_read"];
    let refused = fx.run("db_query {}", &functions).await.result;
    assert_eq!(
        refused,
        Err("NameError: name 'db_query' is not defined".to_owned())
    );
    assert!(fx.run("logs_read {}", &functions).await.result.is_ok());
    // Settings Ovra cannot read give the script no tools at all.
    fx.fs.put(root, ".claude/settings.json", "{not json");
    assert!(fx.run("logs_read {}", &functions).await.result.is_err());
}

#[tokio::test]
async fn after_a_failed_screen_step_a_scripts_later_steps_do_not_run() {
    let fx = fx().await;
    let tools = [
        "browser_click",
        "browser_snapshot",
        "simulator_tap",
        "db_query",
    ];
    // The script catches the failure and goes on, as the driver that
    // deleted 98 drafts did: its later steps stop at Ovra, looks still run.
    let outcome = fx
        .run(
            "try browser_click {\"ref\": \"e1\", \"fail\": true}\n\
             browser_snapshot {}\n\
             try simulator_tap {\"x\": 1, \"y\": 1}\n\
             browser_click {\"ref\": \"e2\"}",
            &tools,
        )
        .await;
    let Err(error) = outcome.result else {
        panic!("{outcome:?}");
    };
    assert!(
        error.contains("not run: browser_click failed earlier in this script"),
        "{error}"
    );
    let calls = fx.host.calls.lock().map(|c| c.clone()).unwrap_or_default();
    assert_eq!(calls, ["browser_click", "browser_snapshot"]);
    // A failed call that is no step on a screen stops nothing.
    let outcome = fx
        .run("try db_query {}\nbrowser_click {\"ref\": \"e3\"}", &tools)
        .await;
    assert!(outcome.result.is_ok(), "{outcome:?}");
    // Each script starts afresh.
    let outcome = fx.run("browser_click {\"ref\": \"e4\"}", &tools).await;
    assert!(outcome.result.is_ok(), "{outcome:?}");
}
