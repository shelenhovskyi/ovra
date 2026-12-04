//! Long runs Ovra owns for agents (`agents::long_runs`).

use super::*;
use crate::fakes::{FakeLongRuns, FakeSandbox};
use crate::services::{ToolCaller, ToolRole};

struct Fx {
    core: Core,
    runs: Arc<FakeLongRuns>,
    agent: Arc<ScriptedAgent>,
    sandbox: Arc<FakeSandbox>,
}

/// A session whose agent starts and waits, then crashes on "crash".
async fn fx(sandboxed: bool) -> Fx {
    let runs = Arc::new(FakeLongRuns::default());
    let agent = ScriptedAgent::new(vec![vec![], vec![Step::Fail("the agent process exited")]]);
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
    let agent = Arc::new(agent);
    let sandbox = Arc::new(FakeSandbox::available());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .long_runs(runs.clone())
        .sandbox(sandbox.clone())
        .data_dir(std::path::PathBuf::from(crate::test_path!("/data")))
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("build it")).await;
    until(&mut rx, AgentStatus::Idle).await;
    Fx {
        core,
        runs,
        agent,
        sandbox,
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
    tokio::task::yield_now().await;
    assert_eq!(fx.agent.started.lock().map(|s| s.len()).unwrap_or(0), 1);
    assert!(last_ovra_note(&transcript(&fx.core).await).is_none());
}
