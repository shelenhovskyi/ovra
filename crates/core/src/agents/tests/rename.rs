//! `agents.rename`: the person names a task.

use super::*;
use crate::fakes::wait;

fn rename(title: &str) -> serde_json::Value {
    json!({"method": "agents.rename", "params": {"session": "s1", "title": title}})
}

#[tokio::test]
async fn a_task_keeps_its_new_name_and_every_client_hears_it() {
    let store = Arc::new(MemorySessions::default());
    let core = restartable(
        ScriptedAgent::new(vec![vec![Step::Say("hi")]]),
        &Arc::new(MemoryProjects::default()),
        &store,
    );
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;

    ok(&core, rename("  Fix the login page\nand the rest")).await;
    loop {
        match Core::next_event(&mut rx).await {
            Some(Event::Agents(AgentsEvent::Renamed { session, title })) => {
                assert_eq!(session.0, "s1");
                assert_eq!(title, "Fix the login page");
                break;
            }
            Some(_) => {}
            None => panic!("core closed before the rename"),
        }
    }
    assert_eq!(sessions(&core).await[0].title, "Fix the login page");
    let kept = crate::services::SessionStore::load(store.as_ref(), 100).unwrap_or_default();
    assert_eq!(kept[0].0.info.title, "Fix the login page");

    assert_eq!(code(&core, rename(" \n ")).await, ErrorCode::BadRequest);
    let gone = json!({"method": "agents.rename", "params": {"session": "s9", "title": "x"}});
    assert_eq!(code(&core, gone).await, ErrorCode::NotFound);
    assert_eq!(sessions(&core).await[0].title, "Fix the login page");
}

fn core_of(agent: &Arc<ScriptedAgent>) -> Core {
    Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .build()
}

async fn renamed(rx: &mut tokio::sync::broadcast::Receiver<Event>) -> String {
    loop {
        match Core::next_event(rx).await {
            Some(Event::Agents(AgentsEvent::Renamed { title, .. })) => return title,
            Some(_) => {}
            None => panic!("core closed before the rename"),
        }
    }
}

#[tokio::test]
async fn as_its_first_turn_starts_the_agent_names_a_task_once() {
    let agent = Arc::new(ScriptedAgent::new(vec![
        vec![Step::Say("hi")],
        vec![Step::Say("again")],
    ]));
    *agent.once.lock().expect("lock") = Some("\"Fix login page.\"\n".into());
    let core = core_of(&agent);
    project(&core).await;
    let mut rx = core.subscribe();
    ok(
        &core,
        start("the login page breaks when\nthe password is long"),
    )
    .await;
    assert_eq!(renamed(&mut rx).await, "Fix login page");
    let info = &sessions(&core).await[0];
    assert_eq!((info.title.as_str(), info.named), ("Fix login page", true));

    let asked = agent.asked_once.lock().expect("lock").clone();
    assert_eq!(asked.len(), 1);
    assert!(
        asked[0]
            .prompt
            .ends_with("<request>\nthe login page breaks when\nthe password is long\n</request>")
    );
    assert_eq!(
        asked[0].level.model,
        Some(crate::protocol::agents::AgentModel::Haiku)
    );
    assert!(asked[0].tools.is_none() && asked[0].resume.is_none());
    assert!(asked[0].sandbox.work_dir_read_only);

    ok(
        &core,
        json!({"method": "agents.send", "params": {"session": "s1", "text": "more"}}),
    )
    .await;
    until(&mut rx, AgentStatus::Working).await;
    until(&mut rx, AgentStatus::Idle).await;
    assert_eq!(agent.asked_once.lock().expect("lock").len(), 1);
}

#[tokio::test]
async fn the_agent_never_names_over_the_person() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Use {
        tool: "Bash",
        input: json!({"command": "ls"}),
    }]]));
    *agent.once.lock().expect("lock") = Some("Agent name".into());
    let core = core_of(&agent);
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::WaitingForApproval).await;
    // The agent's name comes while the first turn works…
    wait::until_async("the agent's name as the title", async || {
        sessions(&core).await[0].title == "Agent name"
    })
    .await;
    // …and the person's replaces it, for good.
    ok(&core, rename("Mine")).await;
    let id = pending_id(&core).await;
    let deny = json!({"method": "permissions.answer", "params": {"id": id, "decision": "deny"}});
    ok(&core, deny).await;
    until(&mut rx, AgentStatus::Idle).await;
    let info = &sessions(&core).await[0];
    assert_eq!((info.title.as_str(), info.named), ("Mine", true));
    assert_eq!(agent.asked_once.lock().expect("lock").len(), 1);
}

#[tokio::test]
async fn a_runtime_that_cannot_name_leaves_the_first_sentence() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("hi")]]));
    let core = core_of(&agent);
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("Go on with it. Then stop\nand more")).await;
    until(&mut rx, AgentStatus::Idle).await;
    wait::until("the naming turn", || {
        !agent.asked_once.lock().expect("lock").is_empty()
    })
    .await;
    wait::settle().await;
    let info = &sessions(&core).await[0];
    assert_eq!((info.title.as_str(), info.named), ("Go on with it", false));
}

async fn kind_heard(rx: &mut tokio::sync::broadcast::Receiver<Event>) -> String {
    loop {
        match Core::next_event(rx).await {
            Some(Event::Agents(AgentsEvent::Kind { kind, .. })) => return kind,
            Some(_) => {}
            None => panic!("core closed before the kind"),
        }
    }
}

#[tokio::test]
async fn the_agent_that_names_a_task_also_says_its_kind() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("hi")]]));
    *agent.once.lock().expect("lock") = Some("Fix login page\nBug.".into());
    let core = core_of(&agent);
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("the login page breaks")).await;
    assert_eq!(kind_heard(&mut rx).await, "bug");
    let info = &sessions(&core).await[0];
    assert_eq!(
        (info.kind.as_deref(), info.kind_chosen),
        (Some("bug"), false)
    );
    let asked = agent.asked_once.lock().expect("lock").clone();
    assert!(asked[0].prompt.contains("feature, improve, bug, refactor"));
}

#[tokio::test]
async fn a_word_off_the_list_is_other_and_the_person_s_kind_stays() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Use {
        tool: "Bash",
        input: json!({"command": "ls"}),
    }]]));
    *agent.once.lock().expect("lock") = Some("Agent name\nspaceship".into());
    let core = core_of(&agent);
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    assert_eq!(kind_heard(&mut rx).await, "other");

    let set = |kind: &str| json!({"method": "agents.set_kind", "params": {"session": "s1", "kind": kind}});
    assert_eq!(code(&core, set("spaceship")).await, ErrorCode::BadRequest);
    ok(&core, set("tests")).await;
    assert_eq!(kind_heard(&mut rx).await, "tests");
    let info = &sessions(&core).await[0];
    assert_eq!(
        (info.kind.as_deref(), info.kind_chosen),
        (Some("tests"), true)
    );
    let gone = json!({"method": "agents.set_kind", "params": {"session": "s9", "kind": "bug"}});
    assert_eq!(code(&core, gone).await, ErrorCode::NotFound);
}

fn core_on_device(agent: &Arc<ScriptedAgent>, here: &Arc<crate::fakes::FakeOnDevice>) -> Core {
    Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(agent.clone())
        .on_device(here.clone())
        .build()
}

#[tokio::test]
async fn the_computer_s_own_model_names_a_task_before_claude() {
    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("hi")]]));
    *agent.once.lock().expect("lock") = Some("Claude's name\nbug\n".into());
    let here = Arc::new(crate::fakes::FakeOnDevice::new(
        "",
        Some("Fix login page\nbug"),
    ));
    let core = core_on_device(&agent, &here);
    project(&core).await;
    let mut rx = core.subscribe();
    ok(
        &core,
        start("the login page breaks when the password is long"),
    )
    .await;
    assert_eq!(renamed(&mut rx).await, "Fix login page");
    assert_eq!(kind_heard(&mut rx).await, "bug");
    let asked = here.asked.lock().expect("lock").clone();
    assert_eq!(asked.len(), 1);
    assert!(
        asked[0]
            .prompt
            .starts_with("<request>\nthe login page breaks")
    );
    assert!(asked[0].instructions.ends_with("name it in English."));
    assert!(!asked[0].instructions.contains("Safari"));
    assert!(asked[0].kinds.iter().any(|k| k == "bug"));
    assert!(agent.asked_once.lock().expect("lock").is_empty());
}

#[tokio::test]
async fn claude_names_it_when_the_own_model_answers_off_language_or_is_turned_off() {
    // A Ukrainian request named in English by the computer's model.
    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("hi")]]));
    *agent.once.lock().expect("lock") = Some("\u{412}\u{438}\u{43f}\u{440}\u{430}\u{432}\u{438}\u{442}\u{438} \u{432}\u{445}\u{456}\u{434}\nbug\n".into());
    let here = Arc::new(crate::fakes::FakeOnDevice::new(
        "",
        Some("Fix the login\nbug"),
    ));
    let core = core_on_device(&agent, &here);
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("\u{441}\u{442}\u{43e}\u{440}\u{456}\u{43d}\u{43a}\u{430} \u{432}\u{445}\u{43e}\u{434}\u{443} \u{43b}\u{430}\u{43c}\u{430}\u{454}\u{442}\u{44c}\u{441}\u{44f}")).await;
    assert_eq!(
        renamed(&mut rx).await,
        "\u{412}\u{438}\u{43f}\u{440}\u{430}\u{432}\u{438}\u{442}\u{438} \u{432}\u{445}\u{456}\u{434}"
    );
    assert_eq!(agent.asked_once.lock().expect("lock").len(), 1);
    let told = here.asked.lock().expect("lock")[0].instructions.clone();
    assert!(told.ends_with("name it in Ukrainian."), "{told}");

    // Turned off: the computer's model is not asked at all.
    let agent = Arc::new(ScriptedAgent::new(vec![vec![Step::Say("hi")]]));
    *agent.once.lock().expect("lock") = Some("Fix login page\nbug\n".into());
    let here = Arc::new(crate::fakes::FakeOnDevice::new(
        "",
        Some("Mend the login\nbug"),
    ));
    let core = core_on_device(&agent, &here);
    project(&core).await;
    ok(
        &core,
        json!({"method": "ondevice.set_names", "params": {"on": false}}),
    )
    .await;
    let mut rx = core.subscribe();
    ok(&core, start("the login page breaks")).await;
    assert_eq!(renamed(&mut rx).await, "Fix login page");
    assert!(here.asked.lock().expect("lock").is_empty());
}
