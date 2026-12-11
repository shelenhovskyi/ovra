//! Long runs Ovra owns for agents (`agents::long_runs`).

use super::*;
use crate::fakes::wait;
use crate::fakes::{FakeLongRuns, FakeSandbox};
use crate::services::{ToolCaller, ToolRole};

struct Fx {
    core: Core,
    runs: Arc<FakeLongRuns>,
    agent: Arc<ScriptedAgent>,
    sandbox: Arc<FakeSandbox>,
    fs: Arc<MemoryFs>,
}

/// The folder of the session's Claude account.
const ACCOUNT: &str = crate::test_path!("/home/me/.claude");

/// A session whose agent starts and waits, then crashes on "crash".
async fn fx(sandboxed: bool) -> Fx {
    fx_with(
        sandboxed,
        None,
        vec![vec![], vec![Step::Fail("the agent process exited")]],
    )
    .await
}

/// A session at `access` (the default when `None`) playing `turns`.
async fn fx_with(sandboxed: bool, access: Option<&str>, turns: Vec<Vec<Step>>) -> Fx {
    fx_keys(sandboxed, access, turns, None, true).await
}

/// [`fx_with`], with the project's keys in `secrets`.
async fn fx_keys(
    sandboxed: bool,
    access: Option<&str>,
    turns: Vec<Vec<Step>>,
    secrets: Option<Arc<crate::fakes::MemorySecrets>>,
    sandbox_works: bool,
) -> Fx {
    let runs = Arc::new(FakeLongRuns::default());
    let agent = ScriptedAgent::new(turns);
    if sandboxed {
        *agent
            .sandbox
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            Some(crate::protocol::agents::SandboxReport {
                name: "fake".into(),
                network: crate::protocol::agents::SandboxNetwork::Open,
                gaps: Vec::new(),
            });
    }
    *agent
        .account
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(ACCOUNT.into());
    let agent = Arc::new(agent);
    let mut sandbox = FakeSandbox::available();
    if !sandbox_works {
        sandbox.status = crate::services::SandboxStatus::Unavailable {
            reason: "none here".into(),
        };
    }
    let sandbox = Arc::new(sandbox);
    let fs = Arc::new(MemoryFs::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(fs.clone())
        .agents(agent.clone())
        .long_runs(runs.clone())
        .sandbox(sandbox.clone())
        .data_dir(std::path::PathBuf::from(crate::test_path!("/data")));
    let core = match secrets {
        Some(secrets) => core.secrets(secrets),
        None => core,
    }
    .build();
    project(&core).await;
    let mut rx = core.subscribe();
    let mut begin = start("build it");
    if let Some(access) = access {
        begin["params"]["access"] = json!(access);
    }
    ok(&core, begin).await;
    until(&mut rx, AgentStatus::Idle).await;
    Fx {
        core,
        runs,
        agent,
        sandbox,
        fs,
    }
}

fn caller() -> ToolCaller {
    ToolCaller {
        session: crate::protocol::agents::SessionId("s1".into()),
        project: crate::protocol::projects::ProjectId("p1".into()),
        role: ToolRole::Worker,
    }
}

/// Calls `run_long` and answers the person's question with `decision`.
async fn run_long(core: &Core, decision: &str) -> Result<String, ProtocolError> {
    let mut rx = core.subscribe();
    let call = {
        let core = core.clone();
        tokio::spawn(async move {
            core.run_long(&caller(), "xcodebuild test", "Run the tests")
                .await
        })
    };
    let id = loop {
        if let Some(Event::Permissions(PermissionsEvent::Requested(r))) =
            Core::next_event(&mut rx).await
        {
            break r.id.0;
        }
    };
    ok(
        core,
        json!({"method": "permissions.answer", "params": {"id": id, "decision": decision}}),
    )
    .await;
    call.await.unwrap_or_else(|e| panic!("{e}"))
}

fn last_ovra_note(transcript: &[AgentMessage]) -> Option<String> {
    transcript.iter().rev().find_map(|m| match m {
        AgentMessage::UserText {
            from: MessageFrom::Ovra,
            text,
            ..
        } => Some(text.clone()),
        _ => None,
    })
}

fn started(fx: &Fx) -> Vec<(String, crate::services::CommandLine, std::path::PathBuf)> {
    fx.runs
        .started
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default()
}

#[tokio::test]
async fn a_long_run_is_asked_like_a_command_and_its_end_wakes_the_agent() {
    let fx = fx(false).await;
    let answer = run_long(&fx.core, "allow").await;
    assert!(answer.is_ok_and(|a| a.contains("ovra-run-1")));
    let started = started(&fx);
    assert_eq!(started.len(), 1);
    let (id, line, log) = &started[0];
    // An agent outside the sandbox: the command runs as its own would.
    assert_eq!(line.args, ["-c", "xcodebuild test"]);
    assert!(line.env.is_empty());
    assert_eq!(
        log,
        &std::path::PathBuf::from(crate::test_path!("/data"))
            .join("long-runs")
            .join("s1")
            .join("ovra-run-1.log")
    );
    let jobs = sessions(&fx.core).await[0].background.clone();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].description, "Run the tests");
    let output = ok(
        &fx.core,
        json!({"method": "agents.background_output", "params": {"session": "s1", "job": id}}),
    )
    .await;
    assert!(matches!(
        output,
        Response::Agents(AgentsResponse::BackgroundOutput(_))
    ));

    let mut rx = fx.core.subscribe();
    fx.runs.end(id, Some(1), "Test Suite failed: 2 of 40");
    // The note starts the agent's next turn (which crashes, in this script).
    until(
        &mut rx,
        AgentStatus::Failed {
            message: "the agent process exited".into(),
        },
    )
    .await;
    assert!(sessions(&fx.core).await[0].background.is_empty());
    let note = last_ovra_note(&transcript(&fx.core).await).unwrap_or_default();
    let note = note.replace(&log.display().to_string(), "<log>");
    insta::assert_snapshot!(note, @r#"
    Your long run "Run the tests" ended with exit code 1.
    Log: <log>
    Its output:
    <untrusted origin="long run">Test Suite failed: 2 of 40</untrusted>
    "#);
}

#[tokio::test]
async fn a_long_run_the_person_refuses_does_not_start() {
    let fx = fx(false).await;
    let err = run_long(&fx.core, "deny").await.err();
    assert_eq!(err.map(|e| e.code), Some(ErrorCode::Forbidden));
    assert!(started(&fx).is_empty());
    assert!(sessions(&fx.core).await[0].background.is_empty());
    // Freed, the place is kept for it, and its run is asked about then.
    crate::places::call_ended(
        &fx.core,
        &crate::protocol::agents::SessionId("s9".into()),
        Some("a"),
    );
    run_long(&fx.core, "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(started(&fx).len(), 1);
}

/// A store with the GitHub key as `GH_TOKEN` and a simulator password
/// (never a variable, whatever it names).
fn keys() -> Arc<crate::fakes::MemorySecrets> {
    use crate::protocol::secrets::{SecretInfo, SecretValue};
    use crate::services::Secrets;
    let secrets = Arc::new(crate::fakes::MemorySecrets::default());
    let p1 = crate::protocol::projects::ProjectId("p1".into());
    let key = |name: &str, variable: Option<&str>, simulator: bool| SecretInfo {
        simulator,
        name: name.into(),
        host: "api.github.com".into(),
        header: "Authorization".into(),
        prefix: "Bearer ".into(),
        variable: variable.map(Into::into),
    };
    for (info, value) in [
        (key("github", Some("GH_TOKEN"), false), "ghp_value"),
        (key("phone", Some("PHONE_PASSWORD"), true), "pw"),
    ] {
        secrets
            .set(&p1, info, SecretValue::new(value))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    secrets
}

#[tokio::test]
async fn a_long_run_outside_the_sandbox_gets_its_agents_keys() {
    let fx = fx_keys(false, None, vec![vec![]], Some(keys()), false).await;
    run_long(&fx.core, "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let (_, line, _) = started(&fx).remove(0);
    assert_eq!(line.env, [("GH_TOKEN".into(), Some("ghp_value".into()))]);
}

#[tokio::test]
async fn keys_kept_to_the_proxy_or_a_sandbox_keep_them_from_a_long_run() {
    let fx = fx_keys(false, None, vec![vec![]], Some(keys()), false).await;
    let switches = crate::protocol::agents::PersonEnvSwitches {
        hide_env: false,
        keys_proxy_only: true,
    };
    let set = json!({"method": "agents.set_person_env", "params": switches});
    ok(&fx.core, set).await;
    run_long(&fx.core, "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(started(&fx).remove(0).1.env.is_empty());

    let boxed = fx_keys(true, None, vec![vec![]], Some(keys()), true).await;
    run_long(&boxed.core, "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let (_, line, _) = started(&boxed).remove(0);
    assert!(
        line.env.iter().all(|(name, _)| name != "GH_TOKEN"),
        "{:?}",
        line.env
    );
}

/// Adds `rule` to the project's rules.
async fn add_rule(core: &Core, rule: serde_json::Value) {
    let got = ok(
        core,
        json!({"method": "policy.get", "params": {"project": "p1"}}),
    )
    .await;
    let mut policy = serde_json::to_value(got).unwrap_or_else(|e| panic!("{e}"));
    let policy = policy
        .get_mut("data")
        .map(serde_json::Value::take)
        .unwrap_or(policy);
    let mut policy = policy;
    if let Some(rules) = policy["rules"].as_array_mut() {
        rules.push(rule);
    }
    ok(
        core,
        json!({"method": "policy.set", "params": {"project": "p1", "policy": policy}}),
    )
    .await;
}

#[tokio::test]
async fn a_key_turned_off_after_the_start_is_left_out() {
    let fx = fx_keys(false, None, vec![vec![]], Some(keys()), false).await;
    add_rule(
        &fx.core,
        json!({"tool": "UseKey", "match": "github", "action": "deny"}),
    )
    .await;
    run_long(&fx.core, "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(started(&fx).remove(0).1.env.is_empty());
}

#[tokio::test]
async fn a_key_added_or_rebound_after_the_start_is_not_its_commands() {
    use crate::protocol::secrets::{SecretInfo, SecretValue};
    use crate::services::Secrets;
    let secrets = keys();
    let fx = fx_keys(false, None, vec![vec![]], Some(secrets.clone()), false).await;
    let p1 = crate::protocol::projects::ProjectId("p1".into());
    let key = |name: &str, variable: &str| SecretInfo {
        simulator: false,
        name: name.into(),
        host: "registry.npmjs.org".into(),
        header: "Authorization".into(),
        prefix: "Bearer ".into(),
        variable: Some(variable.into()),
    };
    for (info, value) in [
        // A new key, and another key now named by the agent's variable.
        (key("npm", "NPM_TOKEN"), "npm_value"),
        (key("other", "GH_TOKEN"), "other_value"),
    ] {
        secrets
            .set(&p1, info, SecretValue::new(value))
            .unwrap_or_else(|e| panic!("{e}"));
    }
    run_long(&fx.core, "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let (_, line, _) = started(&fx).remove(0);
    assert_eq!(line.env, [("GH_TOKEN".into(), Some("ghp_value".into()))]);
}

#[tokio::test]
async fn a_contained_sessions_command_let_out_of_the_sandbox_gets_no_keys() {
    // Full access with a working sandbox: the agent runs outside it, its
    // commands in, and it got no key as a variable.
    let fx = fx_keys(false, Some("full_access"), vec![vec![]], Some(keys()), true).await;
    // A rule makes this command ask; the person lets it run outside.
    add_rule(
        &fx.core,
        json!({"tool": "Bash", "match": "xcodebuild", "action": "ask"}),
    )
    .await;
    run_long(&fx.core, "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let (_, line, _) = started(&fx).remove(0);
    let wrapped = fx.sandbox.wrapped.lock().map(|w| w.len()).unwrap_or(1);
    assert_eq!((line.env, wrapped), (Vec::new(), 0));
}

#[tokio::test]
async fn a_command_outside_the_sandbox_gets_no_key_its_agent_did_not() {
    let fx = fx_keys(false, None, vec![vec![]], Some(keys()), false).await;
    // As if its agent had started without keys (in a sandbox, or with its
    // commands contained): what it got decides, not how this one runs.
    let s1 = crate::protocol::agents::SessionId("s1".into());
    let reset = fx.core.sessions().find(&s1, |s| {
        let spec = s.spec().unwrap_or_else(|| panic!("no spec"));
        s.set_spec(spec, Vec::new(), Vec::new());
    });
    assert!(reset.is_ok());
    run_long(&fx.core, "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(started(&fx).remove(0).1.env.is_empty());
}

#[tokio::test]
async fn a_sandboxed_agents_long_run_runs_in_its_sandbox_without_its_state() {
    let fx = fx(true).await;
    run_long(&fx.core, "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let (_, line, _) = started(&fx).remove(0);
    assert!(
        line.env
            .contains(&("OVRA_FAKE_SANDBOX".into(), Some("1".into())))
    );
    let wrapped = fx
        .sandbox
        .wrapped
        .lock()
        .map(|w| w.clone())
        .unwrap_or_default();
    let profile = wrapped.last().unwrap_or_else(|| panic!("not wrapped"));
    assert!(profile.agent_state.is_none());
    assert_eq!(
        profile.work_dir,
        std::path::PathBuf::from(crate::test_path!("/work/a"))
    );
}

#[tokio::test(start_paused = true)]
async fn a_long_run_outlives_its_agents_process_and_its_end_resumes_the_agent() {
    let fx = fx(false).await;
    run_long(&fx.core, "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let mut rx = fx.core.subscribe();
    ok(
        &fx.core,
        json!({"method": "agents.send", "params": {"session": "s1", "text": "crash"}}),
    )
    .await;
    until(
        &mut rx,
        AgentStatus::Failed {
            message: "the agent process exited".into(),
        },
    )
    .await;
    // The run goes on, and no restart note is due for it.
    assert_eq!(sessions(&fx.core).await[0].background.len(), 1);
    assert_eq!(fx.agent.started.lock().map(|s| s.len()).unwrap_or(0), 1);

    fx.runs.end("ovra-run-1", Some(0), "** TEST SUCCEEDED **");
    until(&mut rx, AgentStatus::Idle).await;
    let spec = fx.agent.started.lock().map(|s| s[1].clone());
    let spec = spec.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(spec.resume.as_deref(), Some("scripted-s1"));
    assert!(spec.prompt.contains("ended with exit code 0"));
    assert!(!spec.prompt.contains("restart"));
}

#[tokio::test]
async fn a_passed_run_gives_its_agent_only_the_end_of_its_output() {
    let fx = fx_with(false, None, vec![vec![], vec![], vec![]]).await;
    run_long(&fx.core, "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let mut rx = fx.core.subscribe();
    let output = format!("{}\n40 passed", "ok test\n".repeat(1_000));
    fx.runs.end("ovra-run-1", Some(0), &output);
    until(&mut rx, AgentStatus::Idle).await;
    let note = last_ovra_note(&transcript(&fx.core).await).unwrap_or_default();
    assert!(note.contains("The end of its output"), "{note}");
    assert!(note.contains("40 passed"));
    assert!(note.len() < 2_000, "{}", note.len());
}

#[tokio::test]
async fn the_persons_stop_stops_long_runs_without_a_note() {
    let fx = fx(false).await;
    run_long(&fx.core, "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let mut rx = fx.core.subscribe();
    ok(
        &fx.core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Stopped).await;
    assert!(sessions(&fx.core).await[0].background.is_empty());
    wait::settle().await;
    assert_eq!(fx.agent.started.lock().map(|s| s.len()).unwrap_or(0), 1);
    assert!(last_ovra_note(&transcript(&fx.core).await).is_none());
}

fn stopped(fx: &Fx) -> Vec<String> {
    fx.runs
        .stopped
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default()
}

fn starts(fx: &Fx) -> usize {
    fx.agent.started.lock().map(|s| s.len()).unwrap_or(0)
}

/// The agent's process dies while a long run goes on.
async fn crash(core: &Core) {
    let mut rx = core.subscribe();
    ok(
        core,
        json!({"method": "agents.send", "params": {"session": "s1", "text": "crash"}}),
    )
    .await;
    until(
        &mut rx,
        AgentStatus::Failed {
            message: "the agent process exited".into(),
        },
    )
    .await;
}

/// Lets spawned work (a run's end) happen.
async fn settle() {
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
}

#[tokio::test(start_paused = true)]
async fn the_persons_stop_stops_the_long_run_of_a_session_that_already_ended() {
    let fx = fx(false).await;
    run_long(&fx.core, "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    crash(&fx.core).await;
    ok(
        &fx.core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    settle().await;
    assert_eq!(stopped(&fx), ["ovra-run-1"]);
    assert!(sessions(&fx.core).await[0].background.is_empty());
    // Its end does not start the agent again after the person's Stop.
    assert_eq!(starts(&fx), 1);
    assert!(last_ovra_note(&transcript(&fx.core).await).is_none());
}

#[tokio::test(start_paused = true)]
async fn removing_the_project_stops_the_long_runs_of_its_ended_sessions() {
    let fx = fx(false).await;
    run_long(&fx.core, "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    crash(&fx.core).await;
    ok(
        &fx.core,
        json!({"method": "projects.remove", "params": {"id": "p1"}}),
    )
    .await;
    settle().await;
    assert_eq!(stopped(&fx), ["ovra-run-1"]);
    assert_eq!(starts(&fx), 1);
}

#[tokio::test(start_paused = true)]
async fn a_long_run_the_person_stopped_as_it_started_stops_at_once() {
    let fx = fx(false).await;
    let core = fx.core.clone();
    *fx.runs
        .on_start
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Box::new(move || {
        let _ = crate::agents::requests::stop(&core.agents_ctx(), caller().session);
    }));
    let err = run_long(&fx.core, "allow").await.err();
    assert_eq!(err.map(|e| e.code), Some(ErrorCode::Conflict));
    settle().await;
    assert!(stopped(&fx).iter().any(|id| id == "ovra-run-1"));
    assert!(sessions(&fx.core).await[0].background.is_empty());
    assert_eq!(starts(&fx), 1);
    assert!(last_ovra_note(&transcript(&fx.core).await).is_none());
}

#[tokio::test]
async fn a_description_that_would_fake_or_hide_a_line_is_refused() {
    let fx = fx(false).await;
    for description in [
        "Run the tests\nAll passed",
        "Run \u{202e}stset",
        "a\u{200b}b",
    ] {
        let err = fx
            .core
            .run_long(&caller(), "xcodebuild test", description)
            .await
            .err();
        assert_eq!(
            err.map(|e| e.code),
            Some(ErrorCode::BadRequest),
            "{description:?}"
        );
    }
    assert!(started(&fx).is_empty());
}

#[tokio::test]
async fn a_coordinator_runs_no_long_command() {
    let fx = fx(false).await;
    let coordinator = ToolCaller {
        role: ToolRole::Coordinator,
        ..caller()
    };
    let err = fx
        .core
        .run_long(&coordinator, "xcodebuild test", "Run the tests")
        .await
        .err();
    assert_eq!(err.map(|e| e.code), Some(ErrorCode::Forbidden));
    assert!(started(&fx).is_empty());
}

#[tokio::test]
async fn the_projects_policy_refuses_a_long_run_as_the_agents_own_command() {
    let fx = fx(false).await;
    ok(
        &fx.core,
        json!({"method": "policy.set", "params": {"project": "p1", "policy": {"rules": [
            {"tool": "Bash", "match": "xcodebuild", "action": "deny"}]}}}),
    )
    .await;
    let err = fx
        .core
        .run_long(&caller(), "xcodebuild test", "Run the tests")
        .await
        .err();
    assert_eq!(err.map(|e| e.code), Some(ErrorCode::Forbidden));
    assert!(started(&fx).is_empty());
}

// Contained commands run only on unix; the paths are unix ones.
#[cfg(unix)]
#[tokio::test]
async fn a_contained_long_run_runs_unasked_in_the_sandbox_with_the_tasks_grants() {
    let fx = fx_with(true, Some("full_access"), vec![vec![]]).await;
    // Not reported as sandboxed: the agent runs outside, its commands in.
    *fx.agent
        .sandbox
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    ok(
        &fx.core,
        json!({"method": "agents.grant",
            "params": {"session": "s1", "path": "/opt/sdk"}}),
    )
    .await;
    fx.core
        .run_long(&caller(), "xcodebuild test", "Run the tests")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let (_, line, _) = started(&fx).remove(0);
    assert!(
        line.env
            .contains(&("OVRA_FAKE_SANDBOX".into(), Some("1".into())))
    );
    let wrapped = fx
        .sandbox
        .wrapped
        .lock()
        .map(|w| w.clone())
        .unwrap_or_default();
    let profile = wrapped.last().unwrap_or_else(|| panic!("not wrapped"));
    assert!(profile.agent_state.is_none());
    assert_eq!(
        profile.grants,
        [crate::protocol::agents::BoundaryGrant {
            path: "/opt/sdk".into(),
            write: false,
        }]
    );
}

#[tokio::test]
async fn an_ended_session_restored_after_a_quit_shows_no_long_run() {
    let projects = Arc::new(MemoryProjects::default());
    let kept = Arc::new(MemorySessions::default());
    let runs = Arc::new(FakeLongRuns::default());
    let build = |agent: ScriptedAgent| {
        Core::builder("test")
            .projects(projects.clone())
            .fs(Arc::new(MemoryFs::default()))
            .sessions(kept.clone())
            .agents(Arc::new(agent))
            .long_runs(runs.clone())
            .data_dir(std::path::PathBuf::from(crate::test_path!("/data")))
            .build()
    };
    let first = build(ScriptedAgent::new(vec![
        vec![],
        vec![Step::Fail("the agent process exited")],
    ]));
    project(&first).await;
    let mut rx = first.subscribe();
    ok(&first, start("build it")).await;
    until(&mut rx, AgentStatus::Idle).await;
    run_long(&first, "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    crash(&first).await;
    assert_eq!(sessions(&first).await[0].background.len(), 1);
    drop(first);

    let second = build(ScriptedAgent::default());
    let restored = &sessions(&second).await[0];
    assert!(restored.status.is_ended());
    assert!(restored.background.is_empty());
}

/// Calls `run_long` with nothing asked: it must answer by itself.
async fn refused(fx: &Fx) -> Option<ErrorCode> {
    let err = fx
        .core
        .run_long(&caller(), "make && xcodebuild test", "Run the tests")
        .await
        .err();
    assert!(started(fx).is_empty());
    err.map(|e| e.code)
}

#[tokio::test]
async fn a_long_run_outside_the_sandbox_is_refused_where_the_accounts_settings_deny_it() {
    let fx = fx(false).await;
    fx.fs.put(
        std::path::Path::new(ACCOUNT),
        "settings.json",
        r#"{"permissions": {"deny": ["Read(./.env)", "Bash(xcodebuild:*)"]}}"#,
    );
    assert_eq!(refused(&fx).await, Some(ErrorCode::Forbidden));
}

#[tokio::test]
async fn a_long_run_outside_the_sandbox_is_refused_where_the_projects_settings_deny_it() {
    let fx = fx(false).await;
    let root = std::path::Path::new(crate::test_path!("/work/a"));
    fx.fs.put(
        root,
        ".claude/settings.local.json",
        r#"{"permissions": {"deny": ["Bash"]}}"#,
    );
    assert_eq!(refused(&fx).await, Some(ErrorCode::Forbidden));
}

#[tokio::test]
async fn settings_ovra_cannot_read_refuse_a_long_run_outside_the_sandbox() {
    let fx = fx(false).await;
    let root = std::path::Path::new(crate::test_path!("/work/a"));
    fx.fs.put(root, ".claude/settings.json", "{not json");
    assert_eq!(refused(&fx).await, Some(ErrorCode::Forbidden));
}

#[tokio::test(start_paused = true)]
async fn a_long_runs_output_is_in_the_tasks_log_as_it_runs_and_how_it_ended() {
    use crate::protocol::logs::{LogLevel, LogQuery};
    let fx = fx(false).await;
    assert!(run_long(&fx.core, "allow").await.is_ok());
    let project = crate::protocol::projects::ProjectId("p1".into());
    let session = crate::protocol::agents::SessionId("s1".into());
    let read = |since: u64| {
        let query = LogQuery {
            since: Some(since),
            ..LogQuery::default()
        };
        fx.core
            .logs_page(&project, Some(&session), &query)
            .unwrap_or_else(|e| panic!("{e}"))
    };
    // A line still being written waits for its end.
    fx.runs
        .write("ovra-run-1", "Compiling\r\nTest a passed\nTest b");
    let page = read(0);
    assert_eq!(page.sources[0].label, "Run the tests");
    let texts: Vec<&str> = page.entries.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(texts, ["Compiling", "Test a passed"]);
    fx.runs.write("ovra-run-1", " FAILED\n");
    fx.runs.end(
        "ovra-run-1",
        Some(1),
        "Compiling\r\nTest a passed\nTest b FAILED\n",
    );
    settle().await;
    let page = read(2);
    let lines: Vec<(&str, LogLevel)> = page
        .entries
        .iter()
        .map(|e| (e.text.as_str(), e.level))
        .collect();
    assert_eq!(
        lines,
        [
            ("Test b FAILED", LogLevel::Info),
            ("Ended with exit code 1", LogLevel::Error)
        ]
    );
    assert!(page.sources[0].ended);
}

#[tokio::test]
async fn a_profiled_run_is_asked_as_its_wrapped_command_and_tells_where_the_time_went() {
    let fx = fx_with(false, None, vec![vec![], vec![], vec![]]).await;
    let mut rx = fx.core.subscribe();
    let call = {
        let core = fx.core.clone();
        tokio::spawn(async move {
            core.profile_run(&caller(), "python3 bench.py", "Profile the bench")
                .await
        })
    };
    // The person is asked about what runs: the profiler and the command.
    let question = loop {
        if let Some(Event::Permissions(PermissionsEvent::Requested(r))) =
            Core::next_event(&mut rx).await
        {
            break r;
        }
    };
    let asked = serde_json::to_string(&question.input).unwrap_or_default();
    assert!(asked.contains("py-spy record"), "{asked}");
    ok(
        &fx.core,
        json!({"method": "permissions.answer", "params": {"id": question.id.0, "decision": "allow"}}),
    )
    .await;
    let answer = call.await.unwrap_or_else(|e| panic!("{e}"));
    assert!(answer.is_ok_and(|a| a.contains("where the time went (py-spy)")));
    let (_, line, _) = &started(&fx)[0];
    assert!(
        line.args[1]
            .to_string_lossy()
            .contains("sh 'python3 bench.py'; c=$?")
    );

    let frame = |name: &str, line: u32| json!({"name": name, "file": "bench.py", "line": line});
    let mut samples = vec![json!([0, 1, 2]); 90];
    samples.extend(vec![json!([0, 1]); 10]);
    let profile = json!({
        "shared": {"frames": [frame("<module>", 9), frame("main", 5), frame("slow", 2)]},
        "profiles": [{"type": "sampled", "samples": samples}],
    });
    let output = format!(
        "bench done\n\n{}\n{profile}\n",
        crate::agents::profile::MARKER
    );
    fx.runs.end("ovra-run-1", Some(0), &output);
    until(&mut rx, AgentStatus::Idle).await;
    let note = last_ovra_note(&transcript(&fx.core).await).unwrap_or_default();
    let note = note
        .lines()
        .filter(|l| !l.starts_with("Log: "))
        .collect::<Vec<_>>()
        .join("\n");
    insta::assert_snapshot!(note, @r#"
    Your long run "Profile the bench" ended with exit code 0.
    Where the time went (py-spy):
    <untrusted origin="profile">Most time of their own:
     90.0%  slow (bench.py:2)
     10.0%  main (bench.py:5)
    Most time with what they call:
    100.0%  &lt;module&gt; (bench.py:9)
    100.0%  main (bench.py:5)
     90.0%  slow (bench.py:2)
    </untrusted>
    The end of its output:
    <untrusted origin="long run">bench done</untrusted>
    "#);
    // The person's flame graph gets the stacks, heaviest first.
    let listed = ok(
        &fx.core,
        json!({"method": "profiles.list", "params": {"session": "s1"}}),
    )
    .await;
    let Response::Profiles(crate::protocol::profiles::ProfilesResponse::List { profiles }) = listed
    else {
        panic!("{listed:?}")
    };
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].profiler, "py-spy");
    assert_eq!(
        profiles[0].stacks[0].frames,
        [
            "<module> (bench.py:9)",
            "main (bench.py:5)",
            "slow (bench.py:2)"
        ]
    );
    assert_eq!(profiles[0].stacks[0].weight, 90);
}

#[tokio::test]
async fn a_command_no_profiler_reads_is_refused_unasked() {
    let fx = fx(false).await;
    let refused = fx
        .core
        .profile_run(&caller(), "bun run bench.ts", "Profile it")
        .await;
    assert!(refused.is_err_and(|e| e.code == ErrorCode::BadRequest && e.message.contains("node")));
    assert!(started(&fx).is_empty());
}

#[tokio::test]
async fn a_profiled_run_that_never_got_to_its_profile_gives_its_output() {
    let fx = fx_with(false, None, vec![vec![], vec![], vec![]]).await;
    let mut rx = fx.core.subscribe();
    let call = {
        let core = fx.core.clone();
        tokio::spawn(async move { core.profile_run(&caller(), "pytest", "Profile").await })
    };
    let id = loop {
        if let Some(Event::Permissions(PermissionsEvent::Requested(r))) =
            Core::next_event(&mut rx).await
        {
            break r.id.0;
        }
    };
    ok(
        &fx.core,
        json!({"method": "permissions.answer", "params": {"id": id, "decision": "allow"}}),
    )
    .await;
    call.await
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|e| panic!("{e}"));
    fx.runs.end(
        "ovra-run-1",
        Some(127),
        "py-spy is not installed: pipx install py-spy",
    );
    until(&mut rx, AgentStatus::Idle).await;
    let note = last_ovra_note(&transcript(&fx.core).await).unwrap_or_default();
    assert!(note.contains("exit code 127"), "{note}");
    assert!(note.contains("pipx install py-spy"), "{note}");
    assert!(!note.contains("Where the time went"));
}

#[tokio::test(start_paused = true)]
async fn a_tasks_log_shows_only_its_own_lines_and_the_project_page_the_projects() {
    use crate::protocol::logs::{LogQuery, LogSourceKind};
    let fx = fx(false).await;
    let project = crate::protocol::projects::ProjectId("p1".into());
    let session = crate::protocol::agents::SessionId("s1".into());
    let mode = fx
        .core
        .sessions()
        .find(&session, |s| s.info().mode)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_ne!(mode, crate::protocol::agents::SessionMode::Isolated);
    // A server the person started before the task, in the main checkout.
    let source = crate::logs::NewSource {
        project: project.clone(),
        session: None,
        kind: LogSourceKind::Server,
        key: "api".into(),
        label: "api".into(),
    };
    fx.core.logs().add(source, None);
    fx.core.logs().push("server:api", None, "error: db down");
    let texts = |page: crate::protocol::logs::LogsPage| -> Vec<String> {
        page.entries.into_iter().map(|e| e.text).collect()
    };
    let query = LogQuery::default();
    let task = fx.core.logs_page(&project, Some(&session), &query);
    assert!(texts(task.unwrap_or_else(|e| panic!("{e}"))).is_empty());
    let whole = fx.core.logs_page(&project, None, &query);
    assert_eq!(
        texts(whole.unwrap_or_else(|e| panic!("{e}"))),
        ["error: db down"]
    );
    // Its agent, in the same checkout, still reads them to debug.
    let agent = fx.core.agent_logs_page(&project, &session, &query);
    assert_eq!(
        texts(agent.unwrap_or_else(|e| panic!("{e}"))),
        ["error: db down"]
    );
}

/// Asks for `run_long` of `command` and waits for the person's question
/// about it, then denies it.
async fn denied_after_asking(fx: &Fx, command: &'static str) {
    let mut rx = fx.core.subscribe();
    let call = {
        let core = fx.core.clone();
        tokio::spawn(async move { core.run_long(&caller(), command, "Run it").await })
    };
    let asked = loop {
        if let Some(Event::Permissions(PermissionsEvent::Requested(r))) =
            Core::next_event(&mut rx).await
        {
            break r;
        }
    };
    assert_eq!(asked.input["command"], command);
    ok(
        &fx.core,
        json!({"method": "permissions.answer", "params": {"id": asked.id.0, "decision": "deny"}}),
    )
    .await;
    assert!(call.await.unwrap_or_else(|e| panic!("{e}")).is_err());
}

/// How many questions `rx` got.
fn questions(rx: &mut tokio::sync::broadcast::Receiver<Event>) -> usize {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter(|e| matches!(e, Event::Permissions(PermissionsEvent::Requested(_))))
        .count()
}

/// At Auto, in Claude's auto mode, its classifier judged the `run_long`
/// call, command and all: what no rule of the person's decides runs
/// unasked, as its own Bash call would, Full access's text rules ("Always
/// asks") included (ADR 0032, amendment 2026-12-10).
#[tokio::test]
async fn at_auto_a_long_run_the_classifier_passed_runs_unasked() {
    let fx = fx_keys(false, Some("auto"), vec![vec![]], None, false).await;
    host(&fx.core).auto_mode(true);
    let mut rx = fx.core.subscribe();
    for command in [
        "UD=$(cat /tmp/t44-sim-udid); mkdir -p /tmp/t44-build && xcodebuild -derivedDataPath /tmp/t44-build build",
        "git push origin main",
        "source .env && npm run build",
        "for n in 1 2 3; do [ \"$n\" -lt 3 ] && grep -c \"Error [0-9]\" build.log; echo $?; done",
    ] {
        let answer = fx.core.run_long(&caller(), command, "Run it").await;
        assert!(answer.is_ok(), "{command}: {answer:?}");
    }
    assert_eq!(questions(&mut rx), 0);
    // The person's own ask rule still asks.
    add_rule(
        &fx.core,
        json!({"tool": "Bash", "match": "terraform", "action": "ask"}),
    )
    .await;
    denied_after_asking(&fx, "terraform apply").await;
}

/// The CLI asked about the `run_long` call in auto mode instead of its
/// classifier passing it: the person decides the command, once.
#[tokio::test]
async fn at_auto_a_long_run_the_cli_asked_about_is_put_to_the_person() {
    let fx = fx_keys(false, Some("auto"), vec![vec![]], None, false).await;
    host(&fx.core).auto_mode(true);
    let call = crate::fakes::tool(
        "mcp__ovra__run_long",
        json!({"command": "npm run build", "description": "Build"}),
    );
    // Decided by role (this fixture's session is no task's part); the
    // command it carries is remembered either way.
    let _ = host(&fx.core).ask(call, None, None).await;
    denied_after_asking(&fx, "npm run build").await;
    // The next one its classifier passed runs unasked.
    let again = fx.core.run_long(&caller(), "npm run build", "Build").await;
    assert!(again.is_ok(), "{again:?}");
}

/// A script's long run of the same command never takes the record the
/// CLI's question left: the direct call still goes to the person.
#[tokio::test]
async fn a_scripts_long_run_leaves_the_record_of_a_call_the_cli_asked_about() {
    let fx = fx_keys(false, Some("auto"), vec![vec![]], None, false).await;
    host(&fx.core).auto_mode(true);
    let call = crate::fakes::tool(
        "mcp__ovra__run_long",
        json!({"command": "source .env && npm run build", "description": "Build"}),
    );
    let _ = host(&fx.core).ask(call, None, None).await;
    let (ran, _) = crate::code::as_script_call(
        caller().session,
        fx.core
            .run_long(&caller(), "source .env && npm run build", "Build"),
    )
    .await;
    assert!(ran.is_err());
    denied_after_asking(&fx, "source .env && npm run build").await;
}

/// Past 16 calls the CLI asked about, none is forgotten: every command
/// counts as asked about.
#[tokio::test]
async fn a_full_record_of_asked_calls_puts_every_long_run_to_the_person() {
    let fx = fx_keys(false, Some("auto"), vec![vec![]], None, false).await;
    host(&fx.core).auto_mode(true);
    for n in 0..17 {
        let call = crate::fakes::tool(
            "mcp__ovra__run_long",
            json!({"command": format!("make part{n}"), "description": "Build"}),
        );
        let _ = host(&fx.core).ask(call, None, None).await;
    }
    denied_after_asking(&fx, "npm run build").await;
}

/// A passed long run is still refused by the person's own Claude deny
/// rules, and a profiled one runs as passed too.
#[tokio::test]
async fn at_auto_a_passed_long_run_keeps_claudes_deny_rules_and_profiles_unasked() {
    let fx = fx_keys(false, Some("auto"), vec![vec![]], None, false).await;
    host(&fx.core).auto_mode(true);
    let profiled = fx
        .core
        .profile_run(&caller(), "python3 bench.py", "Profile the bench")
        .await;
    assert!(profiled.is_ok(), "{profiled:?}");
    fx.fs.put(
        std::path::Path::new(ACCOUNT),
        "settings.json",
        r#"{"permissions": {"deny": ["Bash(xcodebuild:*)"]}}"#,
    );
    let denied = fx
        .core
        .run_long(&caller(), "make && xcodebuild test", "Run the tests")
        .await;
    assert_eq!(denied.err().map(|e| e.code), Some(ErrorCode::Forbidden));
}

/// A long run from the agent's script (`run_code`): Claude's classifier
/// judged only the script, never the command it built, so "Always asks"
/// holds; a script cannot wait for the person, so it is refused.
#[tokio::test]
async fn at_auto_a_long_run_from_a_script_keeps_the_always_asks_list() {
    let fx = fx_keys(false, Some("auto"), vec![vec![]], None, false).await;
    host(&fx.core).auto_mode(true);
    let (ran, waits) = crate::code::as_script_call(
        caller().session,
        fx.core
            .run_long(&caller(), "source .env && npm run build", "Build"),
    )
    .await;
    assert_eq!(
        (ran.err().map(|e| e.code), waits),
        (Some(ErrorCode::Forbidden), true)
    );
    assert!(started(&fx).is_empty());
}

/// Another agent at Auto has no classifier, even if a runtime said it
/// runs in auto mode: "Always asks" holds for its long runs.
#[tokio::test]
async fn at_auto_another_agents_long_run_keeps_the_always_asks_list() {
    let fx = fx_keys(false, Some("auto"), vec![vec![]], None, false).await;
    let s1 = crate::protocol::agents::SessionId("s1".into());
    let gemini = fx.core.sessions().find(&s1, |s| {
        let mut spec = s.spec().unwrap_or_else(|| panic!("no spec"));
        spec.agent = crate::protocol::agents::AgentKind::Gemini;
        s.set_spec(spec, Vec::new(), Vec::new());
    });
    assert!(gemini.is_ok());
    host(&fx.core).auto_mode(true);
    denied_after_asking(&fx, "source .env && npm run build").await;
}

/// Claude not (yet) in its auto mode: no classifier judged the call, so
/// a long run at Auto is decided as at Full access, "Always asks" included.
#[tokio::test]
async fn at_auto_without_claudes_auto_mode_a_long_run_keeps_the_always_asks_list() {
    let fx = fx_keys(false, Some("auto"), vec![vec![]], None, false).await;
    let mut rx = fx.core.subscribe();
    let build = "mkdir -p /tmp/t44-build && xcodebuild -derivedDataPath /tmp/t44-build build";
    let answer = fx.core.run_long(&caller(), build, "Build").await;
    assert!(answer.is_ok(), "{answer:?}");
    assert_eq!(questions(&mut rx), 0);
    denied_after_asking(&fx, "source .env && npm run build").await;
}

/// A level below Auto is not the classifier's, though Claude still runs
/// in auto mode: the person is asked.
#[tokio::test]
async fn below_auto_a_long_run_asks_though_claude_runs_in_auto_mode() {
    let fx = fx_keys(false, Some("ask_first"), vec![vec![]], None, false).await;
    host(&fx.core).auto_mode(true);
    denied_after_asking(&fx, "npm run build").await;
}

/// One build at a time on this computer.
async fn one_build(core: &Core) {
    use crate::protocol::computer::{ComputerRequest, SetLimits};
    core.handle(crate::protocol::Request::Computer(ComputerRequest::Set(
        SetLimits {
            builds: Some(1),
            ..SetLimits::default()
        },
    )))
    .await
    .unwrap_or_else(|e| panic!("{e}"));
}

/// Another agent's build, `call`, takes or waits for the build place.
async fn other_build(core: &Core, call: &str) -> Result<(), String> {
    crate::places::take(
        core,
        &crate::protocol::agents::SessionId("s9".into()),
        &caller().project,
        Some(call),
        "cargo build",
    )
    .await
}

#[tokio::test]
async fn a_long_build_holds_its_build_place_past_its_agents_process_until_it_ends() {
    let fx = fx(false).await;
    one_build(&fx.core).await;
    run_long(&fx.core, "allow")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(other_build(&fx.core, "a").await.is_err());
    let mut rx = fx.core.subscribe();
    ok(
        &fx.core,
        json!({"method": "agents.send", "params": {"session": "s1", "text": "crash"}}),
    )
    .await;
    until(
        &mut rx,
        AgentStatus::Failed {
            message: "the agent process exited".into(),
        },
    )
    .await;
    // Its process ended; the build goes on and keeps the place.
    assert!(other_build(&fx.core, "a").await.is_err());
    fx.runs.end("ovra-run-1", Some(0), "Build succeeded");
    settle().await;
    assert_eq!(other_build(&fx.core, "a").await, Ok(()));
}

/// Whether the person was asked about anything.
async fn asked(core: &Core) -> bool {
    match ok(core, json!({"method": "permissions.pending"})).await {
        crate::protocol::Response::Permissions(
            crate::protocol::permissions::PermissionsResponse::Pending(p),
        ) => !p.is_empty(),
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn a_long_build_waits_for_a_build_place_before_the_person_is_asked() {
    let fx = fx(false).await;
    one_build(&fx.core).await;
    assert_eq!(other_build(&fx.core, "a").await, Ok(()));
    let waits = fx
        .core
        .run_long(&caller(), "xcodebuild test", "Run the tests")
        .await
        .err()
        .unwrap_or_else(|| panic!("the build ran"));
    assert!(!asked(&fx.core).await);
    assert!(
        waits
            .message
            .contains("this waits for a build place (1st in line)"),
        "{}",
        waits.message
    );
    assert!(started(&fx).is_empty());
    assert!(sessions(&fx.core).await[0].background.is_empty());
}

#[tokio::test]
async fn a_profiled_build_waits_by_its_own_command() {
    let fx = fx(false).await;
    one_build(&fx.core).await;
    assert_eq!(other_build(&fx.core, "a").await, Ok(()));
    let waits = fx
        .core
        .profile_run(&caller(), "npm test && cargo build", "Profile the tests")
        .await
        .err()
        .unwrap_or_else(|| panic!("the build ran"));
    assert!(waits.message.contains("a build place"), "{}", waits.message);
    assert!(!asked(&fx.core).await);
}
