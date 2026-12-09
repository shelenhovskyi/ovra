//! Later (`docs/specs/later.md`, ADR 0039): what a project keeps for later.

use super::*;
use crate::protocol::coordinator::{
    CoordinatorEvent, CoordinatorRequest, CoordinatorResponse, LaterFrom, LaterItem, Said,
};

async fn items(core: &Core) -> Vec<LaterItem> {
    match ok(
        core,
        json!({"method": "coordinator.later", "params": {"project": "p1"}}),
    )
    .await
    {
        Response::Coordinator(CoordinatorResponse::Later { items }) => items,
        other => panic!("unexpected {other:?}"),
    }
}

fn titles(items: &[LaterItem]) -> Vec<&str> {
    items.iter().map(|i| i.title.as_str()).collect()
}

async fn core() -> Core {
    let wt = Arc::new(MemoryWorktrees::default());
    wt.put(ROOT, "a.rs", "one\n");
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(Arc::new(ScriptedAgent::new(say())))
        .worktrees(wt)
        .worktrees_dir(PathBuf::from(WORKTREES))
        .build();
    ok(
        &core,
        json!({"method": "projects.add", "params": {"root": ROOT}}),
    )
    .await;
    core
}

async fn add(core: &Core, title: &str, note: Option<&str>) {
    ok(
        core,
        json!({"method": "coordinator.later_add", "params": {"project": "p1", "title": title, "note": note}}),
    )
    .await;
}

/// The next conversation line, skipping other events.
async fn next_line(events: &mut broadcast::Receiver<Event>) -> Said {
    loop {
        if let Ok(Event::Coordinator(CoordinatorEvent::Message {
            entry: Some(entry), ..
        })) = events.recv().await
            && !matches!(entry.said, Said::Report { .. })
        {
            return entry.said;
        }
    }
}

#[tokio::test]
async fn the_person_keeps_orders_edits_and_drops_items_with_undo() {
    let core = core().await;
    assert!(items(&core).await.is_empty());
    let mut events = core.subscribe();
    add(&core, "  Dark mode\n for the paywall ", None).await;
    add(&core, "Retry uploads", Some("  when they time out ")).await;
    add(&core, "Clean old screenshots", None).await;
    let kept = items(&core).await;
    assert_eq!(
        titles(&kept),
        [
            "Dark mode for the paywall",
            "Retry uploads",
            "Clean old screenshots"
        ]
    );
    assert_eq!(kept[1].note.as_deref(), Some("when they time out"));
    assert_eq!(kept[0].from, LaterFrom::You);
    assert_eq!(kept.iter().map(|i| i.id).collect::<Vec<_>>(), [1, 2, 3]);
    // Every change tells the front ends all of it.
    let Ok(Event::Coordinator(CoordinatorEvent::Later { items: told, .. })) = events.recv().await
    else {
        panic!("no event")
    };
    assert_eq!(titles(&told), ["Dark mode for the paywall"]);

    let call_ = |method: &str, params: serde_json::Value| {
        let mut params = params;
        params["project"] = json!("p1");
        json!({"method": method, "params": params})
    };
    ok(
        &core,
        call_("coordinator.later_move", json!({"id": 3, "before": 1})),
    )
    .await;
    ok(&core, call_("coordinator.later_move", json!({"id": 1}))).await;
    assert_eq!(
        titles(&items(&core).await),
        [
            "Clean old screenshots",
            "Retry uploads",
            "Dark mode for the paywall"
        ]
    );
    ok(
        &core,
        call_(
            "coordinator.later_edit",
            json!({"id": 2, "title": "Retry failed uploads"}),
        ),
    )
    .await;
    assert_eq!(items(&core).await[1].note, None);
    let empty = call_("coordinator.later_edit", json!({"id": 2, "title": " "}));
    assert_eq!(code(call(&core, empty).await), ErrorCode::BadRequest);
    let gone = call_("coordinator.later_edit", json!({"id": 9, "title": "x"}));
    assert_eq!(code(call(&core, gone).await), ErrorCode::NotFound);

    // Drop needs no confirmation; Undo puts it back where it stood.
    ok(&core, call_("coordinator.later_drop", json!({"id": 2}))).await;
    ok(&core, call_("coordinator.later_drop", json!({"id": 2}))).await;
    assert_eq!(items(&core).await.len(), 2);
    ok(&core, call_("coordinator.later_undrop", json!({"id": 2}))).await;
    ok(&core, call_("coordinator.later_undrop", json!({"id": 2}))).await;
    assert_eq!(
        titles(&items(&core).await),
        [
            "Clean old screenshots",
            "Retry failed uploads",
            "Dark mode for the paywall"
        ]
    );
}

#[tokio::test]
async fn start_makes_the_title_the_person_s_line_and_starts_a_task_for_it() {
    let core = core().await;
    add(
        &core,
        "Add tests for the share sheet",
        Some("Only the iPhone layout"),
    )
    .await;
    let mut events = core.subscribe();
    ok(
        &core,
        json!({"method": "coordinator.later_start", "params": {"project": "p1", "id": 1}}),
    )
    .await;
    assert_eq!(
        next_line(&mut events).await,
        Said::You {
            text: "Add tests for the share sheet\n\nOnly the iPhone layout".into(),
            context: Vec::new(),
            edited: false,
        }
    );
    let started = next_line(&mut events).await;
    assert!(
        matches!(started, Said::Started { reply_to: 1, .. }),
        "{started:?}"
    );
    assert!(items(&core).await.is_empty());
    let again = json!({"method": "coordinator.later_start", "params": {"project": "p1", "id": 1}});
    assert_eq!(code(call(&core, again).await), ErrorCode::NotFound);
}

#[tokio::test]
async fn not_now_keeps_the_proposed_task_for_later_until_it_starts() {
    let core = core().await;
    ok(
        &core,
        json!({"method": "coordinator.set_decides", "params": {"project": "p1", "decides": "asks"}}),
    )
    .await;
    let mut events = core.subscribe();
    ok(
        &core,
        json!({"method": "coordinator.send", "params": {"project": "p1", "text": "Add a blue theme\nfor the settings page"}}),
    )
    .await;
    next_line(&mut events).await;
    let Said::Proposed { reply_to } = next_line(&mut events).await else {
        panic!("not proposed")
    };
    ok(
        &core,
        json!({"method": "coordinator.not_now", "params": {"project": "p1", "reply_to": reply_to}}),
    )
    .await;
    let kept = items(&core).await;
    assert_eq!(titles(&kept), ["Add a blue theme"]);
    assert_eq!(
        kept[0].note.as_deref(),
        Some("Add a blue theme\nfor the settings page")
    );
    assert_eq!(kept[0].line, Some(reply_to));
    // Start on the line itself takes it out of Later.
    ok(
        &core,
        json!({"method": "coordinator.start", "params": {"project": "p1", "reply_to": reply_to}}),
    )
    .await;
    assert!(items(&core).await.is_empty());
}

#[test]
fn the_request_names_stay() {
    let request: Request = serde_json::from_value(
        json!({"method": "coordinator.later_move", "params": {"project": "p1", "id": 2}}),
    )
    .expect("a request");
    assert_eq!(
        request,
        Request::Coordinator(CoordinatorRequest::LaterMove {
            project: ProjectId("p1".into()),
            id: 2,
            before: None,
        })
    );
}
