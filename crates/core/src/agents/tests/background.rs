//! Work an agent leaves in the background, and what quitting Ovra would stop.

use super::*;
use crate::agents::background::{LINGER, SETTLE};
use crate::protocol::agents::BackgroundKind;

#[tokio::test]
async fn quitting_asks_while_an_agent_works_or_its_command_runs_in_the_background() {
    let core = core_with(ScriptedAgent::new(vec![vec![
        Step::Background(&["Run the tests"]),
        Step::Say("The tests run in the background."),
    ]]));
    project(&core).await;
    assert_eq!(core.quit_warning(), None);
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;
    assert_eq!(
        core.quit_warning().as_deref(),
        Some(
            "An agent is still working. Quitting stops them, with the commands they run in the background. They go on when Ovra opens again."
        )
    );

    ok(
        &core,
        json!({"method": "agents.stop_background", "params": {"session": "s1", "job": "Run the tests"}}),
    )
    .await;
    assert_eq!(sessions(&core).await[0].background, Vec::new());
    assert_eq!(core.quit_warning(), None);
    // Nothing runs any more: there is nothing to read or stop.
    let output = json!({"method": "agents.background_output", "params": {"session": "s1", "job": "Run the tests"}});
    assert_eq!(code(&core, output).await, ErrorCode::NotFound);
}

fn started(agent: &ScriptedAgent) -> Vec<crate::services::AgentSpec> {
    agent.started.lock().map(|s| s.clone()).unwrap_or_default()
}

fn ovra_notes(transcript: Vec<AgentMessage>) -> Vec<String> {
    transcript
        .into_iter()
        .filter_map(|m| match m {
            AgentMessage::UserText {
                from: MessageFrom::Ovra,
                text,
                ..
            } => Some(text),
            _ => None,
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn a_process_that_dies_with_work_in_the_background_goes_on_with_ovras_note() {
    // Each run starts the tests and dies: Ovra goes on once, not over and over.
    let agent = Arc::new(ScriptedAgent::new(vec![vec![
        Step::Background(&["Run the tests"]),
        Step::Fail("the agent process exited"),
    ]]));
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("run the tests")).await;
    for _ in 0..2 {
        until(&mut rx, AgentStatus::Starting).await;
        until(
            &mut rx,
            AgentStatus::Failed {
                message: "the agent process exited".into(),
            },
        )
        .await;
    }
    tokio::time::sleep(SETTLE * 2).await;

    let started = started(&agent);
    assert_eq!(started.len(), 2, "resumed once");
    assert_eq!(started[1].resume.as_deref(), Some("scripted-s1"));
    insta::assert_snapshot!(ovra_notes(transcript(&core).await).join("\n---\n"), @r"
    A restart of your agent process cut the work you left running in the background.
    - Run the tests
    It did not finish and its output is gone. Run it again, then go on with the task.
    ");
    assert!(started[1].prompt.contains("- Run the tests"));
    // Ovra's words alone do not switch the agent's language.
    assert!(
        started[1]
            .prompt
            .contains("<ovra-note>\nWrite whatever the person reads")
    );
    assert!(sessions(&core).await[0].background.is_empty());

    // The second run's cut waits for its next run, whatever starts it.
    ok(
        &core,
        json!({"method": "agents.resume", "params": {"session": "s1", "prompt": "go on"}}),
    )
    .await;
    assert_eq!(ovra_notes(transcript(&core).await).len(), 2);
}

#[tokio::test(start_paused = true)]
async fn the_persons_stop_ends_background_work_without_a_resume_or_a_note() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![
        Step::Background(&["Run the tests"]),
        Step::Say("The tests run in the background."),
    ]]));
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("run the tests")).await;
    until(&mut rx, AgentStatus::Idle).await;
    ok(
        &core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Stopped).await;
    tokio::time::sleep(SETTLE * 2).await;
    assert_eq!(started(&agent).len(), 1);

    ok(
        &core,
        json!({"method": "agents.resume", "params": {"session": "s1", "prompt": "go on"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Idle).await;
    assert_eq!(ovra_notes(transcript(&core).await), Vec::<String>::new());
}

#[tokio::test]
async fn a_quit_while_work_runs_in_the_background_cuts_the_turn_and_says_what_it_cut() {
    let projects = Arc::new(MemoryProjects::default());
    let kept = Arc::new(MemorySessions::default());
    let first = restartable(
        ScriptedAgent::new(vec![vec![
            Step::Background(&["Run the tests"]),
            Step::Say("The tests run in the background."),
        ]]),
        &projects,
        &kept,
    );
    project(&first).await;
    let mut rx = first.subscribe();
    ok(&first, start("run the tests")).await;
    until(&mut rx, AgentStatus::Idle).await;
    drop(first);

    let second = restartable(ScriptedAgent::new(vec![vec![]]), &projects, &kept);
    let before = sessions(&second).await;
    assert!(before[0].interrupted, "its turn waited for the tests");
    assert!(before[0].background.is_empty());
    let mut rx = second.subscribe();
    ok(
        &second,
        json!({"method": "agents.resume_interrupted", "params": {"project": "p1"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Idle).await;
    let notes = ovra_notes(transcript(&second).await);
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(notes[0].contains("- Run the tests"), "{notes:?}");
    assert!(
        notes[1].starts_with("Continued after Ovra closed"),
        "{notes:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_process_that_keeps_dying_while_its_work_runs_goes_on_once_until_the_person_writes() {
    // Each run starts the tests and goes idle; its process then dies.
    let agent = Arc::new(ScriptedAgent::new(vec![
        vec![
            Step::Background(&["Run the tests"]),
            Step::Say("The tests run in the background."),
        ],
        vec![Step::Fail("the agent process exited")],
    ]));
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("run the tests")).await;
    until(&mut rx, AgentStatus::Idle).await;
    let failed = AgentStatus::Failed {
        message: "the agent process exited".into(),
    };
    ok(
        &core,
        json!({"method": "agents.send", "params": {"session": "s1", "text": "and lint"}}),
    )
    .await;
    until(&mut rx, failed.clone()).await;
    // Goes on with Ovra's note; the new run goes idle with the tests again.
    until(&mut rx, AgentStatus::Idle).await;
    assert_eq!(started(&agent).len(), 2);
    // A note from Ovra (not the person) wakes it, and the process dies again.
    let session = crate::protocol::agents::SessionId("s1".into());
    let note = vec![("Your long run ended.".to_owned(), MessageFrom::Ovra)];
    crate::agents::requests::send(&core.agents_ctx(), session, note)
        .unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, failed).await;
    tokio::time::sleep(SETTLE * 2).await;
    assert_eq!(started(&agent).len(), 2, "resumed once only");
}

#[tokio::test(start_paused = true)]
async fn a_watch_left_running_does_not_keep_the_session_at_work() {
    let core = core_with(ScriptedAgent::new(vec![vec![
        Step::Background(&["watch:Device builds finished"]),
        Step::Say("Done; a watch tells me when the builds end."),
    ]]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;
    let info = &sessions(&core).await[0];
    assert_eq!(info.background.len(), 1);
    assert_eq!(info.background[0].kind, BackgroundKind::Watch);
    // Nothing works: no quit warning, nothing waits for it.
    assert_eq!(core.quit_warning(), None);
    assert!(!core.sessions().any_working());
}

#[tokio::test(start_paused = true)]
async fn work_left_running_long_after_the_turn_is_asked_about_once() {
    let core = core_with(ScriptedAgent::new(vec![
        vec![
            Step::Background(&["Wait for the builds", "watch:Builds finished"]),
            Step::Say("The builds run."),
        ],
        vec![Step::Say("Still needed.")],
        vec![Step::Say("Still.")],
    ]));
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;
    tokio::time::sleep(LINGER / 2).await;
    assert_eq!(ovra_notes(transcript(&core).await), Vec::<String>::new());

    tokio::time::sleep(LINGER).await;
    until(&mut rx, AgentStatus::Idle).await;
    insta::assert_snapshot!(ovra_notes(transcript(&core).await).join("\n---\n"), @r"
    Your turn ended 15 min ago, and this still runs in the background, so your task counts as working:
    - Wait for the builds
    Check it is still needed and can end: a wait loop on `pgrep -f` finds its own shell and never ends. Stop what you no longer need; otherwise end your turn with one short line.
    ");
    // The same work is not asked about again.
    tokio::time::sleep(LINGER * 3).await;
    assert_eq!(ovra_notes(transcript(&core).await).len(), 1);
}

#[tokio::test]
async fn restart_to_update_waits_until_no_agent_works() {
    use crate::fakes::FakeUpdates;
    use crate::protocol::update::{UpdateChannel, UpdateRequest, UpdateResponse};
    use std::sync::atomic::Ordering;
    let updates = Arc::new(FakeUpdates::default());
    updates.publish(UpdateChannel::Stable, "99.0.0", "");
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .terminals(Arc::new(EchoTerminals::default()))
        .agents(Arc::new(ScriptedAgent::new(vec![vec![
            Step::Background(&["Run the tests"]),
            Step::Say("The tests run in the background."),
        ]])))
        .updates(updates.clone())
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;
    core.handle(Request::Update(UpdateRequest::Check))
        .await
        .expect("check");

    let state = core.handle(Request::Update(UpdateRequest::Restart)).await;
    let Ok(Response::Update(UpdateResponse::State(state))) = state else {
        panic!("{state:?}");
    };
    assert!(state.waiting);
    assert_eq!(updates.installed.load(Ordering::Relaxed), 0);

    ok(
        &core,
        json!({"method": "agents.stop_background", "params": {"session": "s1", "job": "Run the tests"}}),
    )
    .await;
    tokio::time::timeout(
        std::time::Duration::from_secs(2),
        updates.on_install.notified(),
    )
    .await
    .expect("installed once the agent's work ended");
    assert_eq!(updates.installed.load(Ordering::Relaxed), 1);
}
