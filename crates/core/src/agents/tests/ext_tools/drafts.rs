//! Live drafts (`ext::drafts`): a worker's extension draft is live after
//! the person's Allow, reloads without asking while it brings nothing new,
//! asks again when it does, and never takes a person's extension's id.

use super::*;
use crate::fakes::wait;
use crate::protocol::agents::SessionId;
use crate::protocol::permissions::{PermissionRequest, PermissionsEvent};
use crate::services::{Extensions as _, ToolCaller, ToolRole};

const DRAFT: &str = ".ovra/extensions/acme.hello";

fn draft_folder() -> String {
    format!("{}/{DRAFT}", crate::test_path!("/work/a"))
}

fn hello(id: &str, tools: serde_json::Value) -> Vec<u8> {
    json!({"id": id, "name": "Hello", "version": "1", "agent_tools": tools})
        .to_string()
        .into_bytes()
}

fn greet(reads: bool) -> serde_json::Value {
    json!([{
        "name": "greet", "description": "Says hello.",
        "run": {"program": "echo", "args": ["hi"]}, "reads": reads
    }])
}

fn put(fx: &Fx, id: &str, tools: serde_json::Value) {
    fx.ext.put_folder(
        draft_folder(),
        &[("ovra-extension.json", &hello(id, tools))],
    );
}

fn worker() -> ToolCaller {
    ToolCaller {
        session: SessionId("s1".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Worker,
    }
}

/// Calls `ext_try` for the draft, answering with `answer` each question
/// put to the person, and ending a run it starts with "hi". The result
/// and the questions asked.
async fn try_it(
    fx: &Fx,
    tool: Option<&str>,
    answer: &str,
) -> (Result<String, ProtocolError>, Vec<PermissionRequest>) {
    try_with(fx, tool, None, answer).await
}

/// [`try_it`] for a tool or a palette command.
async fn try_with(
    fx: &Fx,
    tool: Option<&str>,
    command: Option<&str>,
    answer: &str,
) -> (Result<String, ProtocolError>, Vec<PermissionRequest>) {
    let mut rx = fx.core.subscribe();
    let call = {
        let core = fx.core.clone();
        let tool = tool.map(str::to_owned);
        let command = command.map(str::to_owned);
        tokio::spawn(async move {
            core.ext_try(
                &worker(),
                DRAFT,
                tool.as_deref(),
                command.as_deref(),
                json!({}),
            )
            .await
        })
    };
    let before = fx.runs.started.lock().map(|s| s.len()).unwrap_or(0);
    let mut asked = Vec::new();
    wait::until_async("the call, every ask answered", async || {
        if call.is_finished() {
            return true;
        }
        if let Ok(Event::Permissions(PermissionsEvent::Requested(r))) = rx.try_recv() {
            let reply = json!({"method": "permissions.answer",
                "params": {"id": r.id.0, "decision": answer}});
            ok(&fx.core, reply).await;
            asked.push(*r);
        }
        let id = fx
            .runs
            .started
            .lock()
            .ok()
            .and_then(|s| s.get(before).map(|r| r.0.clone()));
        if let Some(id) = id {
            fx.runs.end(&id, Some(0), "hi\n");
        }
        false
    })
    .await;
    (call.await.unwrap_or_else(|e| panic!("{e}")), asked)
}

fn draft_on(fx: &Fx) -> bool {
    crate::ext::handle::on_here(&fx.core, &ProjectId("p1".into()))
        .iter()
        .any(|e| e.manifest.id == "acme.hello" && e.draft.is_some())
}

#[tokio::test]
async fn a_draft_is_live_after_the_person_allows_it_and_its_tool_runs() {
    let fx = fx(true).await;
    put(&fx, "acme.hello", greet(true));
    let (result, asked) = try_it(&fx, Some("greet"), "allow").await;
    let text = result.unwrap_or_else(|e| panic!("{e}"));
    assert!(text.contains("hi"), "{text}");
    // The draft, then its tool by the task's access: a draft's `reads`
    // never runs unasked.
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert_eq!(asked[0].title.as_deref(), Some("Hello (draft) wants to"));
    assert!(
        asked[0].always.is_none() && asked[0].always_prefix.is_none(),
        "a draft is never always allowed"
    );
    assert!(draft_on(&fx));
    let logs = fx
        .core
        .ext_logs(&worker(), DRAFT)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(logs.contains("tool greet") && logs.contains("hi"), "{logs}");
}

#[tokio::test]
async fn a_denied_draft_stays_off() {
    let fx = fx(true).await;
    put(&fx, "acme.hello", greet(true));
    let (result, _) = try_it(&fx, None, "deny").await;
    assert!(result.is_err());
    assert!(!draft_on(&fx));
}

#[tokio::test]
async fn a_change_that_brings_nothing_new_reloads_unasked_and_more_asks_again() {
    let fx = fx(true).await;
    put(&fx, "acme.hello", greet(false));
    assert!(try_it(&fx, None, "allow").await.0.is_ok());
    // Another file beside it: still only what was allowed.
    fx.ext.put_folder(
        draft_folder(),
        &[
            ("ovra-extension.json", &hello("acme.hello", greet(false))),
            ("README.md", b"new"),
        ],
    );
    let (result, asked) = try_it(&fx, None, "allow").await;
    assert!(result.is_ok() && asked.is_empty(), "{asked:?}");
    // A tool that now runs unasked is more: asked, about it alone.
    put(&fx, "acme.hello", greet(true));
    let (result, asked) = try_it(&fx, None, "allow").await;
    assert!(result.is_ok());
    assert_eq!(asked.len(), 1);
    assert_eq!(
        asked[0].title.as_deref(),
        Some("Hello (draft) now also wants to")
    );
}

#[tokio::test]
async fn a_draft_never_takes_the_id_of_an_extension_the_person_added() {
    let fx = fx(true).await;
    put(&fx, "acme.firebase", greet(true));
    let (result, asked) = try_it(&fx, None, "allow").await;
    assert!(result.is_err() && asked.is_empty(), "{result:?}");
    let checked = fx
        .core
        .ext_check(&worker(), DRAFT)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(checked.contains("give the draft another id"), "{checked}");
}

#[tokio::test]
async fn only_a_worker_in_a_trusted_project_makes_drafts_inside_its_folder() {
    let fx = fx(true).await;
    put(&fx, "acme.hello", greet(true));
    let lead = ToolCaller {
        role: ToolRole::Coordinator,
        ..worker()
    };
    assert!(fx.core.ext_check(&lead, DRAFT).await.is_err());
    assert!(fx.core.ext_check(&worker(), "../elsewhere").await.is_err());
    assert!(fx.core.ext_check(&worker(), ".").await.is_err());
    let untrusted = super::fx(false).await;
    put(&untrusted, "acme.hello", greet(true));
    assert!(untrusted.core.ext_check(&worker(), DRAFT).await.is_err());
}

#[tokio::test]
async fn the_draft_card_is_answered_on_the_computer_only() {
    let fx = fx(true).await;
    put(&fx, "acme.hello", greet(false));
    let mut rx = fx.core.subscribe();
    let call = {
        let core = fx.core.clone();
        tokio::spawn(async move { core.ext_try(&worker(), DRAFT, None, None, json!({})).await })
    };
    let request = wait::until_some("the ask", || {
        if let Ok(Event::Permissions(PermissionsEvent::Requested(r))) = rx.try_recv() {
            return Some(r);
        }
        None
    })
    .await;
    assert!(!crate::companion::shows(&Event::Permissions(
        PermissionsEvent::Requested(request.clone())
    )));
    let phone = fx.core.connect_phone("Pixel");
    let answer: Request = serde_json::from_value(json!({"method": "permissions.answer",
        "params": {"id": request.id.0, "decision": "allow"}}))
    .unwrap_or_else(|e| panic!("{e}"));
    let refused = phone.handle(answer).await.map(drop).map_err(|e| e.code);
    assert_eq!(refused, Err(ErrorCode::Forbidden));
    let pending: Request = serde_json::from_value(json!({"method": "permissions.pending"}))
        .unwrap_or_else(|e| panic!("{e}"));
    match phone.handle(pending).await {
        Ok(Response::Permissions(crate::protocol::permissions::PermissionsResponse::Pending(
            p,
        ))) => assert!(p.is_empty(), "{p:?}"),
        other => panic!("unexpected {other:?}"),
    }
    let deny = json!({"method": "permissions.answer",
        "params": {"id": request.id.0, "decision": "deny"}});
    ok(&fx.core, deny).await;
    assert!(call.await.is_ok_and(|r| r.is_err()));
    assert!(!draft_on(&fx));
}

#[tokio::test]
async fn a_draft_s_reading_tool_still_asks_and_reaches_no_other_session() {
    let fx = fx(true).await;
    put(&fx, "acme.hello", greet(true));
    assert!(try_it(&fx, None, "allow").await.0.is_ok());
    host(&fx.core).status(AgentStatus::Working);
    assert!(
        asked(&fx.core, "mcp__ext_acme_hello__greet", json!({})).await,
        "a draft's files change under it"
    );
    assert!(!crate::ext::agent_side::reads(
        &fx.core,
        &SessionId("s1".into()),
        &ProjectId("p1".into()),
        "mcp__ext_acme_hello__greet"
    ));
    let other = crate::ext::agent_side::for_session(
        &fx.core,
        &ProjectId("p1".into()),
        &SessionId("s2".into()),
    )
    .await;
    assert!(
        other.iter().all(|s| s.name != "ext_acme_hello"),
        "{other:?}"
    );
    let own = crate::ext::agent_side::for_session(
        &fx.core,
        &ProjectId("p1".into()),
        &SessionId("s1".into()),
    )
    .await;
    assert!(own.iter().any(|s| s.name == "ext_acme_hello"));
    assert!(
        crate::ext::handle::on_here(&fx.core, &ProjectId("p2".into()))
            .iter()
            .all(|e| e.draft.is_none())
    );
}

#[tokio::test]
async fn ext_logs_gives_only_this_draft_s_runs() {
    let fx = fx(true).await;
    // The person's Firebase runs; a draft taking its id reads none of it.
    let (_, error) = tool(&fx, "emulator_logs", json!({})).await;
    assert!(!error);
    put(&fx, "acme.firebase", greet(true));
    let logs = fx
        .core
        .ext_logs(&worker(), DRAFT)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(!logs.contains("line"), "{logs}");
    assert!(logs.contains("not live"), "{logs}");
}

#[tokio::test]
async fn a_draft_the_person_turned_off_here_asks_again() {
    let fx = fx(true).await;
    put(&fx, "acme.hello", greet(false));
    assert!(try_it(&fx, None, "allow").await.0.is_ok());
    ok(
        &fx.core,
        json!({"method": "ext.set_here",
            "params": {"id": "acme.hello", "project": "p1", "on": false}}),
    )
    .await;
    assert!(!draft_on(&fx));
    let (result, asked) = try_it(&fx, None, "allow").await;
    assert!(result.is_ok());
    assert_eq!(asked.len(), 1);
    assert!(draft_on(&fx));
}

#[tokio::test]
async fn a_link_on_the_way_to_the_draft_is_refused() {
    let fx = fx(true).await;
    put(&fx, "acme.hello", greet(false));
    fx.ext
        .put_link(format!("{}/.ovra", crate::test_path!("/work/a")));
    assert!(fx.core.ext_check(&worker(), DRAFT).await.is_err());
    let (result, asked) = try_it(&fx, None, "allow").await;
    assert!(result.is_err() && asked.is_empty());
}

#[tokio::test]
async fn a_draft_s_palette_command_runs_after_the_access_allows_it() {
    let fx = fx(true).await;
    fx.ext.put_folder(
        draft_folder(),
        &[(
            "ovra-extension.json",
            json!({"id": "acme.hello", "name": "Hello", "version": "1",
                "commands": [{"title": "Say hi", "run": {"program": "echo", "args": ["hi"]}}]})
            .to_string()
            .as_bytes(),
        )],
    );
    // The draft, then the command as a Bash call, both answered Allow.
    let (result, asked) = try_with(&fx, None, Some("Say hi"), "allow").await;
    let text = result.unwrap_or_else(|e| panic!("{e}"));
    assert!(text.contains("`echo hi` exited with 0"), "{text}");
    assert_eq!(
        asked.first().map(|r| r.tool.as_str()),
        Some("mcp__ovra__ext_try")
    );
    let both = try_with(&fx, Some("greet"), Some("Say hi"), "allow").await;
    assert!(both.0.is_err() && both.1.is_empty());
}

#[tokio::test]
async fn a_draft_brings_no_background_or_screens_yet() {
    let fx = fx(true).await;
    fx.ext.put_folder(
        draft_folder(),
        &[(
            "ovra-extension.json",
            json!({"id": "acme.hello", "name": "Hello", "version": "1",
                "side_tab": {"title": "Hello", "entry": "tab/index.html"}})
            .to_string()
            .as_bytes(),
        )],
    );
    let refused = fx.core.ext_check(&worker(), DRAFT).await;
    assert!(
        refused
            .as_ref()
            .is_err_and(|e| e.message.contains("side_tab")),
        "{refused:?}"
    );
}

#[tokio::test]
async fn more_reach_in_the_same_words_shows_everything_it_brings() {
    let fx = fx(true).await;
    put(&fx, "acme.hello", greet(false));
    assert!(try_it(&fx, None, "allow").await.0.is_ok());
    let mut tools = greet(false);
    tools[0]["description"] = json!("Says hello, louder.");
    put(&fx, "acme.hello", tools);
    let (result, asked) = try_it(&fx, None, "allow").await;
    assert!(result.is_ok());
    let text = asked
        .first()
        .and_then(|r| r.reason.as_ref())
        .map(|r| r.text.clone())
        .unwrap_or_default();
    assert!(
        text.starts_with("What it brings changed. It now:\n") && text.contains("greet"),
        "{text}"
    );
}

fn place_draft() -> crate::ext::Draft {
    crate::ext::Draft {
        folder: draft_folder().into(),
        root: crate::test_path!("/work/a").into(),
        project: ProjectId("p1".into()),
        session: SessionId("s1".into()),
    }
}

#[tokio::test]
async fn an_unasked_reload_is_refused_once_the_person_turned_the_draft_off() {
    let fx = fx(true).await;
    put(&fx, "acme.hello", greet(false));
    assert!(try_it(&fx, None, "allow").await.0.is_ok());
    let read = fx
        .ext
        .inspect_draft(
            std::path::Path::new(crate::test_path!("/work/a")),
            std::path::Path::new(&draft_folder()),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    ok(
        &fx.core,
        json!({"method": "ext.set_here",
            "params": {"id": "acme.hello", "project": "p1", "on": false}}),
    )
    .await;
    let refused = fx.core.make_live(&read, place_draft(), false).await;
    assert_eq!(refused.map_err(|e| e.code), Err(ErrorCode::Conflict));
    assert!(!draft_on(&fx));
}

#[tokio::test]
async fn another_draft_taking_the_id_does_not_read_the_earlier_runs() {
    let fx = fx(true).await;
    put(&fx, "acme.hello", greet(false));
    assert!(try_it(&fx, Some("greet"), "allow").await.0.is_ok());
    let read = fx
        .ext
        .inspect_draft(
            std::path::Path::new(crate::test_path!("/work/a")),
            std::path::Path::new(&draft_folder()),
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let other = crate::ext::Draft {
        session: SessionId("s2".into()),
        ..place_draft()
    };
    assert!(fx.core.make_live(&read, other, true).await.is_ok());
    let logs = fx
        .core
        .ext_logs(&worker(), DRAFT)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(logs, "Nothing of this draft ran yet.");
}

async fn set_here_off(fx: &Fx) -> Response {
    ok(
        &fx.core,
        json!({"method": "ext.set_here",
            "params": {"id": "acme.hello", "project": "p1", "on": false}}),
    )
    .await
}

#[tokio::test]
async fn the_person_turns_a_draft_off_whatever_the_agent_changed() {
    let fx = fx(true).await;
    put(&fx, "acme.hello", greet(false));
    assert!(try_it(&fx, None, "allow").await.0.is_ok());
    // A change that brings nothing new, not yet taken by any read.
    fx.ext.put_folder(
        draft_folder(),
        &[
            ("ovra-extension.json", &hello("acme.hello", greet(false))),
            ("README.md", b"more"),
        ],
    );
    set_here_off(&fx).await;
    assert!(!draft_on(&fx));
    // One that brings more: the record keeps the old files, still off.
    assert!(try_it(&fx, None, "allow").await.0.is_ok());
    put(&fx, "acme.hello", greet(true));
    set_here_off(&fx).await;
    put(&fx, "acme.hello", greet(false));
    assert!(!draft_on(&fx), "reverting the files never turns it on");
    ok(
        &fx.core,
        json!({"method": "ext.set", "params": {"id": "acme.hello", "on": false}}),
    )
    .await;
}

#[tokio::test]
async fn the_person_s_add_over_a_draft_starts_afresh() {
    let fx = fx(true).await;
    put(&fx, "acme.hello", greet(false));
    assert!(try_it(&fx, None, "allow").await.0.is_ok());
    ok(
        &fx.core,
        json!({"method": "ext.set_unsandboxed", "params": {"id": "acme.hello", "on": true}}),
    )
    .await;
    ok(
        &fx.core,
        json!({"method": "ext.set_here",
            "params": {"id": "acme.hello", "project": "p2", "on": false}}),
    )
    .await;
    let folder = draft_folder();
    let inspected = match ok(
        &fx.core,
        json!({"method": "ext.inspect", "params": {"folder": folder}}),
    )
    .await
    {
        Response::Ext(ExtResponse::Inspected(i)) => i,
        other => panic!("unexpected {other:?}"),
    };
    assert!(inspected.asks, "a draft's Allow was for one project");
    ok(
        &fx.core,
        json!({"method": "ext.add", "params": {"folder": folder, "hash": inspected.hash}}),
    )
    .await;
    let accepted = fx.ext.accepted().unwrap_or_else(|e| panic!("{e}"));
    let record = &accepted.extensions["acme.hello"];
    assert!(record.draft.is_none() && record.on);
    assert!(record.off_in.is_empty() && !record.unsandboxed);
}

#[tokio::test]
async fn ext_list_tells_of_a_draft_change_it_took_once() {
    let fx = fx(true).await;
    put(&fx, "acme.hello", greet(false));
    assert!(try_it(&fx, None, "allow").await.0.is_ok());
    fx.ext.put_folder(
        draft_folder(),
        &[
            ("ovra-extension.json", &hello("acme.hello", greet(false))),
            ("README.md", b"more"),
        ],
    );
    let changes = |rx: &mut broadcast::Receiver<Event>| {
        std::iter::from_fn(|| rx.try_recv().ok())
            .filter(|e| matches!(e, Event::Ext(crate::protocol::ext::ExtEvent::Changed)))
            .count()
    };
    let list = json!({"method": "ext.list", "params": {"project": "p1"}});
    let mut rx = fx.core.subscribe();
    ok(&fx.core, list.clone()).await;
    assert_eq!(changes(&mut rx), 1);
    ok(&fx.core, list).await;
    assert_eq!(changes(&mut rx), 0);
}
