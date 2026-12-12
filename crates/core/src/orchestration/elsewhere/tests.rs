use crate::fakes::wait;
use std::sync::Arc;

use serde_json::json;
use tokio::sync::broadcast;

use super::super::publish::tests::{Fx, call, fx_in, ok};
use crate::fakes::Step;
use crate::protocol::agents::{AgentMessage, MessageFrom, SessionId};
use crate::protocol::orchestration::OrchestrationResponse;
use crate::protocol::permissions::{PermissionRequest, PermissionsEvent};
use crate::protocol::policy::AccessLevel;
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, Event, ProtocolError, Response};
use crate::services::{ToolCaller, ToolRole};
use crate::{Core, Started};

/// Folders as the person's system writes them: Ovra cleans a folder it is
/// given to the system's own separators, so `C:/work/x` reads `C:\work\x`.
const DOCS: &str = if cfg!(windows) {
    r"C:\work\product-docs"
} else {
    "/work/product-docs"
};
const TASK: &str = "Add the row subscription_see_other_plans to strings.csv.";
const SUMMARY: &str = "Adds the other-plans row to strings.csv: the subscription screen shows it.";

/// The lead of the task in `p1`, and a second project `product-docs`
/// (`p2`) that is a git repository.
async fn fx() -> Fx {
    let f = fx_in(vec![vec![Step::Say("done")]], None).await;
    f.wt.put(DOCS, "strings.csv", "key,text\n");
    ok(
        &f.core,
        json!({"method": "projects.add", "params": {"root": DOCS}}),
    )
    .await;
    f
}

fn lead() -> ToolCaller {
    ToolCaller {
        session: SessionId("s1".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Coordinator,
    }
}

async fn asked(rx: &mut broadcast::Receiver<Event>) -> PermissionRequest {
    loop {
        match Core::next_event(rx).await {
            Some(Event::Permissions(PermissionsEvent::Requested(request))) => return *request,
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
}

/// Asks for a task in `product-docs`, answers the card with `answer`
/// (allow, always or deny) and returns the card and the result.
async fn answered(f: &Fx, answer: &str) -> (PermissionRequest, Result<Started, ProtocolError>) {
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let start = tokio::spawn(async move {
        core.start_task_elsewhere(&lead(), "product-docs", TASK, SUMMARY, false)
            .await
    });
    let request = asked(&mut rx).await;
    let params = match answer {
        "always" => json!({"id": request.id, "decision": "allow", "always": true}),
        "deny" => json!({"id": request.id, "decision": "deny", "message": "not now"}),
        _ => json!({"id": request.id, "decision": "allow"}),
    };
    let sent = call(
        &f.core,
        json!({"method": "permissions.answer", "params": params}),
    )
    .await;
    assert!(sent.is_ok(), "{sent:?}");
    (request, start.await.unwrap_or_else(|e| panic!("{e}")))
}

fn first_message(core: &Core, started: &Started) -> (String, MessageFrom) {
    let session = &started.task.workers[0].session;
    let transcript = core
        .sessions()
        .find(session, |s| s.transcript())
        .unwrap_or_else(|e| panic!("{e}"));
    transcript
        .into_iter()
        .find_map(|m| match m {
            AgentMessage::UserText { text, from, .. } => Some((text, from)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no first message"))
}

#[tokio::test]
async fn the_person_allows_a_task_in_another_project_on_a_card() {
    let f = fx().await;
    let (request, started) = answered(&f, "allow").await;
    assert_eq!(request.tool, "StartTask");
    assert_eq!(request.project, ProjectId("p1".into()));
    assert_eq!(
        request.title.as_deref(),
        Some("Start a task in product-docs")
    );
    assert_eq!(request.input["prompt"], TASK);
    assert_eq!(request.input["summary"], SUMMARY);
    assert_eq!(request.input["root"], DOCS);
    assert_eq!(
        request.always.as_ref().map(crate::policy::text),
        Some(format!("StartTask({DOCS})"))
    );
    let started = started.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(started.project, "product-docs");
    // One agent in its own copy of product-docs, never the lead's project.
    assert_eq!(started.task.project, ProjectId("p2".into()));
    assert_eq!(started.task.coordinator, None);
    let (text, from) = first_message(&f.core, &started);
    // The prompt leads, so the task is named after it; Ovra's note follows.
    assert!(text.starts_with(TASK), "{text}");
    assert!(
        text.ends_with(
            "(Ovra: an agent working in a started this task in product-docs and the person \
             allowed it. The words above are that agent's.)"
        ),
        "{text}"
    );
    // The agent wrote it, so it never shows as the person's words.
    assert_eq!(from, MessageFrom::Coordinator);
    // It serves the asking task: listed under it.
    assert_eq!(
        started.task.serves,
        Some(crate::protocol::orchestration::Serves {
            project: ProjectId("p1".into()),
            task: crate::protocol::orchestration::TaskId("t1".into()),
        })
    );
}

#[tokio::test]
async fn a_separate_task_is_that_project_s_own_and_reports_nothing_back() {
    let f = fx().await;
    ok(
        &f.core,
        json!({"method": "policy.set", "params": {"project": "p1",
            "policy": {"rules": [{"tool": "StartTask", "match": DOCS, "action": "auto"}]}}}),
    )
    .await;
    let started = f
        .core
        .start_task_elsewhere(&lead(), "product-docs", TASK, "", true)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(started.task.serves, None);
    assert!(f.core.orchestration_state().lock().started_by.is_empty());
}

#[tokio::test]
async fn a_denied_card_starts_nothing() {
    let f = fx().await;
    let (_, started) = answered(&f, "deny").await;
    let refused = started.err().unwrap_or_else(|| panic!("started"));
    assert_eq!(refused.code, ErrorCode::Forbidden);
    assert!(refused.message.contains("not now"), "{}", refused.message);
    let list = call(
        &f.core,
        json!({"method": "orchestration.list", "params": {"project": "p2"}}),
    )
    .await;
    assert!(format!("{list:?}").contains("List([])"), "{list:?}");
}

#[tokio::test]
async fn always_allow_saves_a_rule_for_that_project_only() {
    let f = fx().await;
    let (_, started) = answered(&f, "always").await;
    assert!(started.is_ok(), "{started:?}");
    let policy = f
        .core
        .project_store()
        .policy(&ProjectId("p1".into()))
        .unwrap_or_else(|e| panic!("{e}"));
    let rules: Vec<String> = policy.rules.iter().map(crate::policy::text).collect();
    assert_eq!(rules, [format!("StartTask({DOCS})")]);
    // The next two start without a card: nobody answers here.
    for _ in 0..2 {
        let again = f
            .core
            .start_task_elsewhere(&lead(), "Product-Docs", "Fix a typo.", "", false)
            .await;
        assert_eq!(again.map(|s| s.task.project), Ok(ProjectId("p2".into())));
    }
    // Then the person sees a card again: no loop queues tasks unseen.
    let (request, _) = answered(&f, "deny").await;
    assert_eq!(request.tool, "StartTask");
}

#[tokio::test]
async fn across_the_wall_between_groups_the_card_asks_whatever_the_rules() {
    let f = fx().await;
    let (_, started) = answered(&f, "always").await;
    assert!(started.is_ok(), "{started:?}");
    // The lead's project goes into a group: its saved rule no longer
    // carries its text over to product-docs unseen.
    ok(
        &f.core,
        json!({"method": "projects.group", "params": {"name": "client", "projects": ["p1"]}}),
    )
    .await;
    let (request, _) = answered(&f, "deny").await;
    assert_eq!(request.tool, "StartTask");
}

#[tokio::test]
async fn a_task_started_elsewhere_asks_before_it_starts_another() {
    let f = fx().await;
    let (_, started) = answered(&f, "allow").await;
    let started = started.unwrap_or_else(|e| panic!("{e}"));
    // product-docs always allows tasks in the first project...
    let root = super::super::publish::tests::ROOT;
    ok(
        &f.core,
        json!({"method": "policy.set", "params": {"project": "p2",
            "policy": {"rules": [{"tool": "StartTask", "match": root, "action": "auto"}]}}}),
    )
    .await;
    // ...yet its task, started by an agent, still asks.
    let child = ToolCaller {
        session: started.task.workers[0].session.clone(),
        project: ProjectId("p2".into()),
        role: ToolRole::Worker,
    };
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let start = tokio::spawn(async move {
        core.start_task_elsewhere(&child, "a", "Go on.", "", false)
            .await
    });
    let request = asked(&mut rx).await;
    assert_eq!(request.title.as_deref(), Some("Start a task in a"));
    start.abort();
}

#[tokio::test]
async fn a_session_that_plans_first_starts_nothing_elsewhere() {
    let f = fx().await;
    let plan = json!({"method": "orchestration.start", "params": {"project": "p1",
        "prompt": "fix", "solo": true, "plan_first": true}});
    let Response::Orchestration(OrchestrationResponse::Task(task)) = ok(&f.core, plan).await else {
        panic!("no task");
    };
    let planner = ToolCaller {
        session: task.workers[0].session.clone(),
        project: ProjectId("p1".into()),
        role: ToolRole::Worker,
    };
    let refused = f
        .core
        .start_task_elsewhere(&planner, "product-docs", TASK, "", false)
        .await
        .err()
        .unwrap_or_else(|| panic!("started"));
    assert_eq!(refused.code, ErrorCode::Forbidden);
    assert!(
        refused.message.starts_with("Plan first"),
        "{}",
        refused.message
    );
}

#[tokio::test]
async fn a_deny_rule_refuses_without_a_card() {
    let f = fx().await;
    ok(
        &f.core,
        json!({"method": "policy.set", "params": {"project": "p1",
            "policy": {"rules": [{"tool": "StartTask", "action": "deny"}]}}}),
    )
    .await;
    let refused = f
        .core
        .start_task_elsewhere(&lead(), "product-docs", TASK, "", false)
        .await
        .err()
        .unwrap_or_else(|| panic!("started"));
    assert_eq!(refused.code, ErrorCode::Forbidden);
    // The rule's text, which names folders, stays in the audit log.
    assert!(
        !refused.message.contains("StartTask"),
        "{}",
        refused.message
    );
}

#[tokio::test]
async fn only_another_known_project_can_be_named() {
    let f = fx().await;
    let core = &f.core;
    let missing = core
        .start_task_elsewhere(&lead(), "backend", TASK, "", false)
        .await;
    let missing = missing.err().unwrap_or_else(|| panic!("started"));
    assert_eq!(missing.code, ErrorCode::NotFound);
    assert!(
        missing.message.contains("product-docs"),
        "{}",
        missing.message
    );
    let own = core
        .start_task_elsewhere(&lead(), "a", TASK, "", false)
        .await;
    assert_eq!(own.err().map(|e| e.code), Some(ErrorCode::BadRequest));
    let hidden = core
        .start_task_elsewhere(&lead(), "product-docs", "Add \u{202e}this", "", false)
        .await;
    assert_eq!(hidden.err().map(|e| e.code), Some(ErrorCode::BadRequest));
    // Counted in characters, as the tool's schema counts them: 600 two-byte letters reach the card.
    let mut rx = core.subscribe();
    let wide = "\u{e9}".repeat(600);
    let waits = {
        let core = core.clone();
        tokio::spawn(async move {
            core.start_task_elsewhere(&lead(), "product-docs", TASK, &wide, false)
                .await
        })
    };
    assert_eq!(
        asked(&mut rx).await.input["summary"]
            .as_str()
            .map(|s| s.chars().count()),
        Some(600)
    );
    waits.abort();
    let long = "a".repeat(601);
    for summary in ["Adds \u{202e}this", long.as_str()] {
        let refused = core
            .start_task_elsewhere(&lead(), "product-docs", TASK, summary, false)
            .await;
        assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::BadRequest));
    }
}

const BACKEND: &str = if cfg!(windows) {
    r"C:\work\backend"
} else {
    "/work/backend"
};

/// Asks for a task in `project`, answers the first card with Allow and
/// returns the card and the result.
async fn allowed_in(
    f: &Fx,
    project: &'static str,
) -> (PermissionRequest, Result<Started, ProtocolError>) {
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let start = tokio::spawn(async move {
        core.start_task_elsewhere(&lead(), project, TASK, "", false)
            .await
    });
    let request = asked(&mut rx).await;
    let sent = call(
        &f.core,
        json!({"method": "permissions.answer",
            "params": {"id": request.id, "decision": "allow"}}),
    )
    .await;
    assert!(sent.is_ok(), "{sent:?}");
    (request, start.await.unwrap_or_else(|e| panic!("{e}")))
}

#[tokio::test]
async fn a_folder_ovra_does_not_list_opens_as_a_project_on_one_allow() {
    let f = fx().await;
    f.wt.put(BACKEND, "main.go", "package main\n");
    let (request, started) = allowed_in(&f, BACKEND).await;
    assert_eq!(request.tool, "StartTask");
    assert_eq!(
        request.title.as_deref(),
        Some("Open backend and start a task there")
    );
    assert_eq!(request.input["root"], BACKEND);
    assert_eq!(request.input["new_project"], true);
    let started = started.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(started.project, "backend");
    let backend = f
        .core
        .project_store()
        .list()
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .find(|p| p.root == BACKEND)
        .unwrap_or_else(|| panic!("not opened"));
    assert_eq!(started.task.project, backend.id);
}

#[tokio::test]
async fn a_known_project_named_by_its_folder_path_asks_as_by_its_name() {
    let f = fx().await;
    let (request, started) = allowed_in(&f, DOCS).await;
    assert_eq!(
        request.title.as_deref(),
        Some("Start a task in product-docs")
    );
    assert_eq!(request.input["new_project"], false);
    assert_eq!(started.map(|s| s.task.project), Ok(ProjectId("p2".into())));
}

#[tokio::test]
async fn a_denied_folder_is_not_opened() {
    let f = fx().await;
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let start = tokio::spawn(async move {
        core.start_task_elsewhere(&lead(), BACKEND, TASK, "", false)
            .await
    });
    let request = asked(&mut rx).await;
    let sent = call(
        &f.core,
        json!({"method": "permissions.answer",
            "params": {"id": request.id, "decision": "deny"}}),
    )
    .await;
    assert!(sent.is_ok(), "{sent:?}");
    let refused = start.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    let roots: Vec<String> = f
        .core
        .project_store()
        .list()
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .map(|p| p.root)
        .collect();
    assert!(!roots.iter().any(|r| r == BACKEND), "{roots:?}");
}

#[tokio::test]
async fn folders_that_cannot_become_a_project_are_refused_without_a_card() {
    let f = fx().await;
    let own = super::super::publish::tests::ROOT;
    let inside = format!("{own}/sub");
    let refused = [
        crate::test_path!("/"),
        crate::test_path!("/Users/me"),
        crate::test_path!("/home/me"),
        crate::test_path!("/work"),
        own,
        inside.as_str(),
        crate::test_path!("/work/x/../a"),
        crate::test_path!("/work/backend/.git"),
        crate::test_path!("/Users/me/.ssh"),
        crate::test_path!("/work/back\u{202e}end"),
        crate::test_path!("/etc"),
        crate::test_path!("/work/product-docs/api"),
        crate::test_path!("/work/backend/.ovra-copies/t1"),
    ];
    for folder in refused {
        let result = f
            .core
            .start_task_elsewhere(&lead(), folder, TASK, "", false)
            .await;
        assert_eq!(
            result.err().map(|e| e.code),
            Some(ErrorCode::BadRequest),
            "{folder}"
        );
    }
}

#[tokio::test]
async fn the_asking_agent_reads_the_started_task_s_answer_when_it_ends() {
    let f = fx().await;
    let mut rx = f.core.subscribe();
    let (_, started) = answered(&f, "allow").await;
    let started = started.unwrap_or_else(|e| panic!("{e}"));
    let worker = started.task.workers[0].session.clone();
    let told = |core: &Core| {
        core.sessions()
            .find(&SessionId("s1".into()), |s| s.transcript())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|m| match m {
                AgentMessage::UserText {
                    text,
                    from: MessageFrom::Ovra,
                    ..
                } => Some(text),
                _ => None,
            })
            .filter(|t| t.contains("the task you started in product-docs"))
            .collect::<Vec<_>>()
    };
    while told(&f.core).is_empty() {
        assert!(Core::next_event(&mut rx).await.is_some(), "core closed");
    }
    let said = told(&f.core);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("finished its turn"), "{}", said[0]);
    // Its answer is that agent's words, marked so.
    assert!(said[0].contains("done"), "{}", said[0]);
    assert!(said[0].contains("<untrusted"), "{}", said[0]);
    // Told once: the started agent's later turns are not passed on.
    assert!(
        !f.core
            .orchestration_state()
            .lock()
            .started_by
            .contains_key(&worker)
    );
}

#[tokio::test]
async fn a_link_to_another_place_is_refused_and_left_out_of_the_list() {
    let projects = Arc::new(crate::fakes::MemoryProjects::default());
    let f = super::super::publish::tests::fx_with_projects(
        vec![vec![Step::Say("done")]],
        None,
        projects.clone(),
    )
    .await;
    let link = if cfg!(windows) {
        r"C:\work\innocent"
    } else {
        "/work/innocent"
    };
    projects
        .links
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(link.to_owned(), crate::test_path!("/Users/me").to_owned());
    let (_, started) = allowed_in(&f, link).await;
    let refused = started.err().unwrap_or_else(|| panic!("started"));
    assert!(refused.message.contains("link"), "{}", refused.message);
    let roots = roots(&f.core);
    assert!(!roots.iter().any(|r| r.contains("/Users/me")), "{roots:?}");
}

#[tokio::test]
async fn a_folder_that_is_not_a_repository_leaves_no_project_behind() {
    let f = fx().await;
    // No git repository at /work/notes: nothing to copy.
    let (_, started) = allowed_in(&f, crate::test_path!("/work/notes")).await;
    assert!(started.is_err(), "{started:?}");
    let roots = roots(&f.core);
    assert!(!roots.iter().any(|r| r.ends_with("notes")), "{roots:?}");
}

fn roots(core: &Core) -> Vec<String> {
    core.project_store()
        .list()
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .map(|p| p.root)
        .collect()
}

#[tokio::test]
async fn at_bypass_a_task_starts_elsewhere_without_a_card() {
    let f = fx().await;
    f.wt.put(BACKEND, "main.go", "package main\n");
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "check the backend", "access": "bypass"}});
    let Response::Orchestration(OrchestrationResponse::Task(task)) = ok(&f.core, start).await
    else {
        panic!("no task");
    };
    let boss = ToolCaller {
        session: task
            .coordinator
            .clone()
            .unwrap_or_else(|| panic!("no lead")),
        project: ProjectId("p1".into()),
        role: ToolRole::Coordinator,
    };
    // Nobody answers a card here: it opens the folder and starts, twice:
    // first at the level a new project gets (Edit files in this core,
    // Auto in the app)...
    let level = |started: &Started| {
        f.core
            .sessions()
            .find(&started.task.workers[0].session, |s| s.info().access)
    };
    let first = f
        .core
        .start_task_elsewhere(&boss, BACKEND, "Check the menu endpoints.", "", false)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(level(&first), Ok(Some(AccessLevel::EditFiles)));
    // ...then, with the person's Bypass there too, at most Auto: Bypass
    // never crosses to another repository by itself.
    let mut policy = f
        .core
        .project_store()
        .policy(&first.task.project)
        .unwrap_or_else(|e| panic!("{e}"));
    policy.full_access = true;
    policy.bypass = true;
    f.core
        .project_store()
        .set_policy(&first.task.project, &policy)
        .unwrap_or_else(|e| panic!("{e}"));
    let second = f
        .core
        .start_task_elsewhere(&boss, BACKEND, "Check /app/user.", "", false)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(level(&second), Ok(Some(AccessLevel::Auto)));
    // ...and then the person sees a card, so no loop queues tasks unseen.
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let third = tokio::spawn(async move {
        core.start_task_elsewhere(&boss, BACKEND, TASK, "", false)
            .await
    });
    let request = asked(&mut rx).await;
    assert_eq!(request.title.as_deref(), Some("Start a task in backend"));
    third.abort();
}

#[tokio::test]
async fn a_stopped_asking_agent_is_never_started_again_by_the_answer() {
    let f = fx().await;
    let lead_id = SessionId("s1".into());
    ok(
        &f.core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    let mut rx = f.core.subscribe();
    while !f
        .core
        .sessions()
        .find(&lead_id, |s| s.status().is_ended())
        .unwrap_or(false)
    {
        assert!(Core::next_event(&mut rx).await.is_some(), "core closed");
    }
    // A rule lets the stopped lead's last call start the task without a card.
    ok(
        &f.core,
        json!({"method": "policy.set", "params": {"project": "p1",
            "policy": {"rules": [{"tool": "StartTask", "match": DOCS, "action": "auto"}]}}}),
    )
    .await;
    let started = f
        .core
        .start_task_elsewhere(&lead(), "product-docs", TASK, "", false)
        .await;
    assert!(started.is_ok(), "{started:?}");
    wait::stays("the lead ended", || {
        f.core
            .sessions()
            .find(&lead_id, |s| s.status().is_ended())
            .unwrap_or(false)
    })
    .await;
    let (status, told) = f
        .core
        .sessions()
        .find(&lead_id, |s| {
            let told = s.transcript().into_iter().any(|m| {
                matches!(m, AgentMessage::UserText { text, .. } if text.contains("the task you started"))
            });
            (s.status().clone(), told)
        })
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(status.is_ended(), "{status:?}");
    assert!(!told);
}

#[tokio::test]
async fn an_allowed_task_runs_at_the_asking_task_s_level_and_the_card_says_which() {
    let f = fx().await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "check the docs", "access": "edit_files"}});
    let Response::Orchestration(OrchestrationResponse::Task(task)) = ok(&f.core, start).await
    else {
        panic!("no task");
    };
    let boss = ToolCaller {
        session: task
            .coordinator
            .clone()
            .unwrap_or_else(|| panic!("no lead")),
        project: ProjectId("p1".into()),
        role: ToolRole::Coordinator,
    };
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let start = tokio::spawn(async move {
        core.start_task_elsewhere(&boss, "product-docs", TASK, "", false)
            .await
    });
    let request = asked(&mut rx).await;
    assert_eq!(request.input["access"], "edit_files");
    let sent = call(
        &f.core,
        json!({"method": "permissions.answer",
            "params": {"id": request.id, "decision": "allow"}}),
    )
    .await;
    assert!(sent.is_ok(), "{sent:?}");
    let started = start
        .await
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|e| panic!("{e}"));
    let access = f
        .core
        .sessions()
        .find(&started.task.workers[0].session, |s| s.info().access);
    assert_eq!(access, Ok(Some(AccessLevel::EditFiles)));
}

#[tokio::test]
async fn a_project_set_to_ask_first_keeps_its_level_for_a_task_another_starts() {
    let f = fx().await;
    let docs = ProjectId("p2".into());
    let mut policy = f
        .core
        .project_store()
        .policy(&docs)
        .unwrap_or_else(|e| panic!("{e}"));
    policy.quiet = false;
    policy.full_access = false;
    policy.auto = false;
    f.core
        .project_store()
        .set_policy(&docs, &policy)
        .unwrap_or_else(|e| panic!("{e}"));
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "check the docs", "access": "work_alone"}});
    let Response::Orchestration(OrchestrationResponse::Task(task)) = ok(&f.core, start).await
    else {
        panic!("no task");
    };
    let boss = ToolCaller {
        session: task
            .coordinator
            .clone()
            .unwrap_or_else(|| panic!("no lead")),
        project: ProjectId("p1".into()),
        role: ToolRole::Coordinator,
    };
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let start = tokio::spawn(async move {
        core.start_task_elsewhere(&boss, "product-docs", TASK, "", false)
            .await
    });
    let request = asked(&mut rx).await;
    assert_eq!(request.input["access"], "ask_first");
    let sent = call(
        &f.core,
        json!({"method": "permissions.answer",
            "params": {"id": request.id, "decision": "allow"}}),
    )
    .await;
    assert!(sent.is_ok(), "{sent:?}");
    let started = start
        .await
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(started.task.project, docs);
    let access = f
        .core
        .sessions()
        .find(&started.task.workers[0].session, |s| s.info().access);
    assert_eq!(access, Ok(Some(AccessLevel::AskFirst)));
}

#[tokio::test]
async fn a_folder_the_person_adds_while_the_card_waits_keeps_its_level() {
    let f = fx().await;
    f.wt.put(BACKEND, "main.go", "package main\n");
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let start = tokio::spawn(async move {
        core.start_task_elsewhere(&lead(), BACKEND, TASK, "", false)
            .await
    });
    let request = asked(&mut rx).await;
    assert_eq!(request.input["new_project"], true);
    // The person adds the folder by hand and sets it to Ask first.
    let Response::Projects(crate::protocol::projects::ProjectsResponse::Project(added)) = ok(
        &f.core,
        json!({"method": "projects.add", "params": {"root": BACKEND}}),
    )
    .await
    else {
        panic!("no project");
    };
    let mut policy = f
        .core
        .project_store()
        .policy(&added.id)
        .unwrap_or_else(|e| panic!("{e}"));
    policy.quiet = false;
    policy.full_access = false;
    policy.auto = false;
    f.core
        .project_store()
        .set_policy(&added.id, &policy)
        .unwrap_or_else(|e| panic!("{e}"));
    let sent = call(
        &f.core,
        json!({"method": "permissions.answer",
            "params": {"id": request.id, "decision": "allow"}}),
    )
    .await;
    assert!(sent.is_ok(), "{sent:?}");
    let started = start
        .await
        .unwrap_or_else(|e| panic!("{e}"))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(started.task.project, added.id);
    let access = f
        .core
        .sessions()
        .find(&started.task.workers[0].session, |s| s.info().access);
    assert_eq!(access, Ok(Some(AccessLevel::AskFirst)));
    // The person's project stays.
    assert!(f.core.project_store().get(&added.id).is_ok());
}

/// A lead at Bypass whose browser read the web starts nothing elsewhere
/// unseen (owner 2026-12-10).
#[tokio::test]
async fn after_its_browser_read_the_web_bypass_asks_before_a_task_elsewhere() {
    let f = fx().await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "check the docs", "access": "bypass"}});
    let Response::Orchestration(OrchestrationResponse::Task(task)) = ok(&f.core, start).await
    else {
        panic!("no task");
    };
    let boss = ToolCaller {
        session: task
            .coordinator
            .clone()
            .unwrap_or_else(|| panic!("no lead")),
        project: ProjectId("p1".into()),
        role: ToolRole::Coordinator,
    };
    crate::browser::navigation::mark_read_the_web(&f.core, &boss.session);
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let asking = tokio::spawn(async move {
        core.start_task_elsewhere(&boss, "product-docs", TASK, "", false)
            .await
    });
    let request = asked(&mut rx).await;
    assert_eq!(request.tool, "StartTask");
    asking.abort();
}

/// A worktree `git worktree add` made beside a project (here the task's
/// own, `a`, and the listed `product-docs`) never becomes a project of its
/// own: the same repository would be listed twice, and the agent that made
/// it may remove its folder. A worktree of a repository Ovra does not list
/// may (its card asks).
#[tokio::test]
async fn a_worktree_of_a_listed_project_never_becomes_a_project() {
    use crate::services::Checkout;
    let projects = Arc::new(crate::fakes::MemoryProjects::default());
    let f = super::super::publish::tests::fx_with_projects(
        vec![vec![Step::Say("done")]],
        None,
        projects.clone(),
    )
    .await;
    ok(
        &f.core,
        json!({"method": "projects.add", "params": {"root": DOCS}}),
    )
    .await;
    let own = super::super::publish::tests::ROOT;
    let own_v3 = crate::test_path!("/work/a-v3");
    let docs_2x = crate::test_path!("/work/product-docs-2x");
    let other_wt = crate::test_path!("/work/other-wt");
    let checkout = |repository: &str, linked| Checkout {
        repository: repository.into(),
        linked,
    };
    {
        let mut checkouts = projects
            .checkouts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let own_git = format!("{own}/.git");
        let docs_git = format!("{DOCS}/.git");
        checkouts.insert(own.into(), checkout(&own_git, false));
        checkouts.insert(DOCS.into(), checkout(&docs_git, false));
        checkouts.insert(own_v3.into(), checkout(&own_git, true));
        checkouts.insert(docs_2x.into(), checkout(&docs_git, true));
        let other_git = crate::test_path!("/work/other/.git");
        checkouts.insert(other_wt.into(), checkout(other_git, true));
    }
    for (folder, names) in [(own_v3, "own project"), (docs_2x, "product-docs")] {
        let result = f
            .core
            .start_task_elsewhere(&lead(), folder, TASK, "", false)
            .await;
        let refused = result.err().unwrap_or_else(|| panic!("{folder} started"));
        assert_eq!(refused.code, ErrorCode::BadRequest, "{folder}");
        assert!(refused.message.contains("worktree"), "{}", refused.message);
        assert!(refused.message.contains(names), "{}", refused.message);
    }
    let roots = roots(&f.core);
    assert!(
        !roots.iter().any(|r| r == own_v3 || r == docs_2x),
        "{roots:?}"
    );
    f.wt.put(other_wt, "main.go", "package main\n");
    let (request, started) = allowed_in(&f, other_wt).await;
    assert_eq!(request.input["new_project"], true);
    assert!(started.is_ok(), "{started:?}");
}

/// ADR 0042 decision 8 (A5, from Orca): tasks agents start in other
/// projects nest at most four deep. The count rides on the task, not on
/// its link back, and a task at the limit starts none, before any card.
#[tokio::test]
async fn tasks_agents_start_nest_at_most_four_deep() {
    let f = fx().await;
    // Each started task's own agent starts the next, back and forth between
    // the two projects.
    let mut from = lead();
    for (level, to) in ["product-docs", "a", "product-docs", "a"]
        .iter()
        .enumerate()
    {
        let started = start_from(&f, &from, to).await;
        let started = started.unwrap_or_else(|e| panic!("level {}: {e}", level + 1));
        let task = &started.task;
        from = ToolCaller {
            session: task.workers[0].session.clone(),
            project: task.project.clone(),
            role: ToolRole::Worker,
        };
    }
    // A fifth level is refused at once, with no card.
    let refused = f
        .core
        .start_task_elsewhere(&from, "product-docs", TASK, SUMMARY, false)
        .await;
    let err = refused
        .err()
        .unwrap_or_else(|| panic!("a fifth level started"));
    assert_eq!(err.code, ErrorCode::Forbidden);
    assert!(err.message.contains("4 agents"), "{}", err.message);
}

/// `from` starts a task in `project`; each card it brings is allowed.
async fn start_from(f: &Fx, from: &ToolCaller, project: &str) -> Result<Started, ProtocolError> {
    let mut rx = f.core.subscribe();
    let (core, from, project) = (f.core.clone(), from.clone(), project.to_owned());
    let mut start = tokio::spawn(async move {
        core.start_task_elsewhere(&from, &project, TASK, SUMMARY, false)
            .await
    });
    loop {
        tokio::select! {
            done = &mut start => return done.unwrap_or_else(|e| panic!("{e}")),
            event = Core::next_event(&mut rx) => match event {
                Some(Event::Permissions(PermissionsEvent::Requested(r))) => {
                    let allow = json!({"method": "permissions.answer",
                        "params": {"id": r.id, "decision": "allow"}});
                    let sent = call(&f.core, allow).await;
                    assert!(sent.is_ok(), "{sent:?}");
                }
                Some(_) => {}
                None => panic!("core closed"),
            },
        }
    }
}
