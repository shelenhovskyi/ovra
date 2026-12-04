use serde_json::json;
use tokio::sync::broadcast;

use super::super::publish::tests::{Fx, call, fx_in, ok};
use crate::fakes::Step;
use crate::protocol::agents::{AgentMessage, MessageFrom, SessionId};
use crate::protocol::orchestration::OrchestrationResponse;
use crate::protocol::permissions::{PermissionRequest, PermissionsEvent};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, Event, ProtocolError, Response};
use crate::services::{ToolCaller, ToolRole};
use crate::{Core, Started};

const DOCS: &str = crate::test_path!("/work/product-docs");
const TASK: &str = "Add the row subscription_see_other_plans to strings.csv.";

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
        core.start_task_elsewhere(&lead(), "product-docs", TASK)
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
            AgentMessage::UserText { text, from } => Some((text, from)),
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
            .start_task_elsewhere(&lead(), "Product-Docs", "Fix a typo.")
            .await;
        assert_eq!(again.map(|s| s.task.project), Ok(ProjectId("p2".into())));
    }
    // Then the person sees a card again: no loop queues tasks unseen.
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
    let start = tokio::spawn(async move { core.start_task_elsewhere(&child, "a", "Go on.").await });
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
        .start_task_elsewhere(&planner, "product-docs", TASK)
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
        .start_task_elsewhere(&lead(), "product-docs", TASK)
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
    let missing = core.start_task_elsewhere(&lead(), "backend", TASK).await;
    let missing = missing.err().unwrap_or_else(|| panic!("started"));
    assert_eq!(missing.code, ErrorCode::NotFound);
    assert!(
        missing.message.contains("product-docs"),
        "{}",
        missing.message
    );
    let own = core.start_task_elsewhere(&lead(), "a", TASK).await;
    assert_eq!(own.err().map(|e| e.code), Some(ErrorCode::BadRequest));
    let hidden = core
        .start_task_elsewhere(&lead(), "product-docs", "Add \u{202e}this")
        .await;
    assert_eq!(hidden.err().map(|e| e.code), Some(ErrorCode::BadRequest));
}
