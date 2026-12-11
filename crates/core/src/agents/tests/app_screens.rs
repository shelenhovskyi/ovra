//! Tool servers' screens (MCP Apps, ADR 0041): served, listed, and the
//! calls they make decided in the core.

use crate::fakes::wait;
use std::sync::Mutex;

use super::*;
use crate::fakes::FakeAppPages;
use crate::protocol::apps::{AppsEvent, AppsResponse, Screen};
use crate::services::{BoxFuture, ScreenServer, ShownScreen};

/// A server whose screens may call `refresh` only; it answers every call
/// with what it was sent, and keeps it.
#[derive(Debug, Default)]
struct Echo {
    sent: Mutex<Vec<(String, serde_json::Value)>>,
}

impl ScreenServer for Echo {
    fn screen_may_call(&self, tool: &str) -> bool {
        tool == "refresh"
    }
    fn call<'a>(
        &'a self,
        method: &'a str,
        params: serde_json::Value,
    ) -> BoxFuture<'a, std::result::Result<serde_json::Value, String>> {
        Box::pin(async move {
            held(&self.sent).push((method.to_owned(), params.clone()));
            Ok(json!({"echo": params}))
        })
    }
}

fn held<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

struct Fx {
    core: Core,
    pages: Arc<FakeAppPages>,
    server: Arc<Echo>,
    audit: Arc<crate::fakes::MemoryAudit>,
    fs: Arc<MemoryFs>,
}

async fn fx() -> Fx {
    let pages = Arc::new(FakeAppPages::default());
    let audit = Arc::new(crate::fakes::MemoryAudit::default());
    let fs = Arc::new(MemoryFs::default());
    let core = Core::builder("test")
        .audit(audit.clone())
        .projects(Arc::new(MemoryProjects::default()))
        .fs(fs.clone())
        .agents(Arc::new(ScriptedAgent::new(vec![vec![]])))
        .app_pages(pages.clone())
        .build();
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("chart it")).await;
    until(&mut rx, AgentStatus::Idle).await;
    Fx {
        core,
        pages,
        server: Arc::new(Echo::default()),
        audit,
        fs,
    }
}

fn shown(server: &Arc<Echo>, html: &str) -> ShownScreen {
    ShownScreen {
        server: "docs".into(),
        tool: "chart".into(),
        tool_use_id: "toolu_1".into(),
        input: json!({"q": "sales"}),
        result: json!({"content": [], "structuredContent": {"n": 3}}),
        html: html.into(),
        meta: json!({"csp": {"connectDomains": ["https://api.example.com", "http://evil.test"]}}),
        connection: server.clone(),
    }
}

async fn list(core: &Core) -> Vec<Screen> {
    match ok(
        core,
        json!({"method": "apps.list", "params": {"session": "s1"}}),
    )
    .await
    {
        Response::Apps(AppsResponse::List(screens)) => screens,
        other => panic!("unexpected {other:?}"),
    }
}

fn call_json(method: &str, params: serde_json::Value) -> serde_json::Value {
    json!({"method": "apps.call", "params": {
        "session": "s1", "screen": "1", "method": method, "params": params}})
}

#[tokio::test]
async fn a_screen_is_served_from_its_own_origin_and_listed_with_its_data() {
    let fx = fx().await;
    let mut rx = fx.core.subscribe();
    host(&fx.core)
        .screen_shown(shown(&fx.server, "<p>chart</p>"))
        .await;
    let shown_event = loop {
        if let Some(Event::Apps(AppsEvent::Shown(screen))) = Core::next_event(&mut rx).await {
            break screen;
        }
    };
    // Reported without a sandbox: the agent reaches the web itself.
    assert!(!shown_event.ask_first);
    assert_eq!(shown_event.hosts, ["https://api.example.com"]);
    assert_eq!(list(&fx.core).await, std::slice::from_ref(&shown_event));
    let served = held(&fx.pages.served).clone();
    assert_eq!(served.len(), 1);
    assert_eq!(served[0].0, "s1/docs");
    assert!(
        served[0]
            .1
            .csp
            .contains("connect-src https://api.example.com;")
    );
    let data = ok(
        &fx.core,
        json!({"method": "apps.data", "params": {"session": "s1", "screen": "1"}}),
    )
    .await;
    assert_eq!(
        serde_json::to_value(data).unwrap_or_default()["data"]["result"]["structuredContent"],
        json!({"n": 3})
    );
    // Another session's screens are not its.
    let other = json!({"method": "apps.data", "params": {"session": "s9", "screen": "1"}});
    assert_eq!(code(&fx.core, other).await, ErrorCode::NotFound);
}

#[tokio::test]
async fn a_screen_reads_its_own_resources_but_calls_only_its_tools_after_the_card() {
    let fx = fx().await;
    host(&fx.core).screen_shown(shown(&fx.server, "<p/>")).await;
    let read = ok(
        &fx.core,
        call_json("resources/read", json!({"uri": "ui://docs/x", "extra": 1})),
    )
    .await;
    assert_eq!(
        serde_json::to_value(read).unwrap_or_default()["data"],
        json!({"echo": {"uri": "ui://docs/x"}})
    );
    for (method, params) in [
        ("resources/read", json!({"uri": "file:///etc/passwd"})),
        ("tools/call", json!({"name": "chart"})),
        ("sampling/createMessage", json!({})),
    ] {
        assert_eq!(
            code(&fx.core, call_json(method, params)).await,
            ErrorCode::Forbidden,
            "{method}"
        );
    }
    // A tool the screen may call: the person is asked on the task's card.
    let core = fx.core.clone();
    let called = tokio::spawn(async move {
        call(
            &core,
            call_json(
                "tools/call",
                json!({"name": "refresh", "arguments": {"a": 1}, "x": 2}),
            ),
        )
        .await
    });
    let id = wait::until_some_async("the approval card", async || {
        assert!(!called.is_finished(), "the call ended unasked");
        if let Response::Permissions(PermissionsResponse::Pending(p)) =
            ok(&fx.core, json!({"method": "permissions.pending"})).await
            && let Some(request) = p.first()
        {
            assert_eq!(request.tool, "mcp__docs__refresh");
            assert_eq!(
                request.title.as_deref(),
                Some("docs screen wants to run refresh")
            );
            return Some(request.id.0.clone());
        }
        None
    })
    .await;
    ok(
        &fx.core,
        json!({"method": "permissions.answer", "params": {"id": id, "decision": "allow"}}),
    )
    .await;
    let answer = called.await.unwrap_or_else(|e| panic!("{e}"));
    assert!(answer.is_ok(), "{answer:?}");
    let sent = held(&fx.server.sent).clone();
    assert_eq!(
        sent.last(),
        Some(&(
            "tools/call".to_owned(),
            json!({"name": "refresh", "arguments": {"a": 1}})
        ))
    );
}

#[tokio::test]
async fn closed_screens_call_nothing_and_their_origins_stop() {
    let fx = fx().await;
    host(&fx.core).screen_shown(shown(&fx.server, "<p/>")).await;
    host(&fx.core).servers_closed();
    assert!(list(&fx.core).await[0].closed);
    assert_eq!(held(&fx.pages.closed).clone(), ["s1/docs"]);
    let read = call_json("resources/read", json!({"uri": "ui://docs/x"}));
    assert_eq!(code(&fx.core, read).await, ErrorCode::Forbidden);
}

#[tokio::test]
async fn a_screen_makes_at_most_thirty_calls_a_minute() {
    let fx = fx().await;
    host(&fx.core).screen_shown(shown(&fx.server, "<p/>")).await;
    let read = || call_json("resources/read", json!({"uri": "ui://docs/x"}));
    for _ in 0..30 {
        ok(&fx.core, read()).await;
    }
    assert_eq!(code(&fx.core, read()).await, ErrorCode::Forbidden);
}

#[tokio::test]
async fn a_screen_too_large_is_not_shown() {
    let fx = fx().await;
    let big = "x".repeat(crate::apps::MAX_HTML + 1);
    host(&fx.core).screen_shown(shown(&fx.server, &big)).await;
    assert!(list(&fx.core).await.is_empty());
}

fn refresh(arguments: serde_json::Value) -> serde_json::Value {
    call_json(
        "tools/call",
        json!({"name": "refresh", "arguments": arguments}),
    )
}

async fn pending(core: &Core) -> Vec<crate::protocol::permissions::PermissionRequest> {
    match ok(core, json!({"method": "permissions.pending"})).await {
        Response::Permissions(PermissionsResponse::Pending(p)) => p,
        other => panic!("unexpected {other:?}"),
    }
}

/// Waits until `n` cards are open.
async fn cards(core: &Core, n: usize) -> Vec<crate::protocol::permissions::PermissionRequest> {
    wait::until_some_async(&format!("{n} cards"), async || {
        let open = pending(core).await;
        (open.len() >= n).then_some(open)
    })
    .await
}

/// The screen notes of the activity log: allowed, note.
fn screen_notes(audit: &crate::fakes::MemoryAudit) -> Vec<(bool, String)> {
    use crate::protocol::audit::AuditEvent;
    use crate::services::AuditLog;
    audit
        .list(
            &crate::protocol::projects::ProjectId("p1".into()),
            Default::default(),
            100,
        )
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| match e.event {
            AuditEvent::ToolDecided { allowed, note, .. } => Some((allowed, note?)),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_fifth_call_at_once_is_refused_without_a_card_and_the_task_stays_idle() {
    let fx = fx().await;
    host(&fx.core).screen_shown(shown(&fx.server, "<p/>")).await;
    let mut asked = Vec::new();
    for n in 0..4 {
        let core = fx.core.clone();
        asked.push(tokio::spawn(async move {
            call(&core, refresh(json!({"n": n}))).await
        }));
    }
    let open = cards(&fx.core, 4).await;
    assert_eq!(
        code(&fx.core, refresh(json!({}))).await,
        ErrorCode::Forbidden
    );
    assert_eq!(pending(&fx.core).await.len(), 4);
    // A screen's card is not the agent's: the task does not wait on it.
    assert_eq!(sessions(&fx.core).await[0].status, AgentStatus::Idle);
    for request in open {
        ok(
            &fx.core,
            json!({"method": "permissions.answer", "params": {"id": request.id.0, "decision": "deny"}}),
        )
        .await;
    }
    for asked in asked {
        let answer = asked.await.unwrap_or_else(|e| panic!("{e}"));
        assert!(answer.is_err());
    }
    assert_eq!(sessions(&fx.core).await[0].status, AgentStatus::Idle);
    assert!(
        screen_notes(&fx.audit)
            .iter()
            .all(|(allowed, note)| !allowed && note == "Asked by the screen of docs")
    );
}

#[tokio::test]
async fn the_projects_deny_rule_refuses_before_any_card_and_keys_offer_no_rule() {
    let fx = fx().await;
    host(&fx.core).screen_shown(shown(&fx.server, "<p/>")).await;
    let set = |rules: serde_json::Value| {
        json!({"method": "policy.set", "params": {"project": "p1", "policy": {
            "saved_answers": true, "rules": rules}}})
    };
    ok(
        &fx.core,
        set(json!([{"tool": "mcp__docs__refresh", "action": "deny"}])),
    )
    .await;
    // Even input naming a key: the deny rule answers first, with no card.
    let key = json!({"path": "~/.ssh/id_ed25519"});
    assert_eq!(
        code(&fx.core, refresh(key.clone())).await,
        ErrorCode::Forbidden
    );
    assert!(pending(&fx.core).await.is_empty());
    assert_eq!(
        screen_notes(&fx.audit),
        [(false, "Asked by the screen of docs".to_owned())]
    );
    // A saved rule allows the call where saved answers count...
    ok(
        &fx.core,
        set(json!([{"tool": "mcp__docs", "action": "auto"}])),
    )
    .await;
    assert!(call(&fx.core, refresh(json!({}))).await.is_ok());
    assert_eq!(
        screen_notes(&fx.audit).last(),
        Some(&(true, "Asked by the screen of docs".to_owned()))
    );
    // ...but input naming a key still asks, offering no rule.
    let core = fx.core.clone();
    let asked = tokio::spawn(async move { call(&core, refresh(key)).await });
    let open = cards(&fx.core, 1).await;
    assert_eq!(open[0].always, None);
    assert_eq!(
        open[0].reason.as_ref().and_then(|r| r.kind.as_deref()),
        Some("screen")
    );
    // The phone never shows the screen, so it does not answer its card.
    assert!(crate::companion::desktop_only(&open[0]));
    ok(
        &fx.core,
        json!({"method": "permissions.answer", "params": {"id": open[0].id.0, "decision": "deny"}}),
    )
    .await;
    assert!(asked.await.unwrap_or_else(|e| panic!("{e}")).is_err());
}

#[tokio::test]
async fn without_saved_answers_a_rule_does_not_allow_the_call() {
    let fx = fx().await;
    host(&fx.core).screen_shown(shown(&fx.server, "<p/>")).await;
    ok(
        &fx.core,
        json!({"method": "policy.set", "params": {"project": "p1", "policy": {
            "rules": [{"tool": "mcp__docs", "action": "auto"}]}}}),
    )
    .await;
    let core = fx.core.clone();
    let asked = tokio::spawn(async move { call(&core, refresh(json!({}))).await });
    let open = cards(&fx.core, 1).await;
    assert_eq!(open[0].tool, "mcp__docs__refresh");
    ok(
        &fx.core,
        json!({"method": "permissions.answer", "params": {"id": open[0].id.0, "decision": "allow"}}),
    )
    .await;
    assert!(asked.await.unwrap_or_else(|e| panic!("{e}")).is_ok());
}

#[tokio::test]
async fn a_screen_waits_for_the_press_where_the_network_is_limited() {
    let fx = fx().await;
    host(&fx.core).sandboxed(Some(crate::protocol::agents::SandboxReport {
        name: "bubblewrap".into(),
        network: crate::protocol::agents::SandboxNetwork::Proxy,
        gaps: vec![],
    }));
    host(&fx.core).screen_shown(shown(&fx.server, "<p/>")).await;
    assert!(list(&fx.core).await[0].ask_first);
}

#[tokio::test]
async fn a_session_ending_while_the_person_is_asked_runs_nothing() {
    let fx = fx().await;
    host(&fx.core).screen_shown(shown(&fx.server, "<p/>")).await;
    let core = fx.core.clone();
    let asked = tokio::spawn(async move { call(&core, refresh(json!({}))).await });
    let open = cards(&fx.core, 1).await;
    host(&fx.core).servers_closed();
    ok(
        &fx.core,
        json!({"method": "permissions.answer", "params": {"id": open[0].id.0, "decision": "allow"}}),
    )
    .await;
    assert!(asked.await.unwrap_or_else(|e| panic!("{e}")).is_err());
    assert!(held(&fx.server.sent).is_empty());
}

#[tokio::test]
async fn a_session_keeps_its_newest_fifty_screens() {
    let fx = fx().await;
    for _ in 0..51 {
        host(&fx.core).screen_shown(shown(&fx.server, "<p/>")).await;
    }
    let screens = list(&fx.core).await;
    assert_eq!(screens.len(), 50);
    assert_eq!(screens[0].id.0, "2");
}

#[tokio::test]
async fn the_projects_claude_settings_deny_the_whole_server() {
    let fx = fx().await;
    host(&fx.core).screen_shown(shown(&fx.server, "<p/>")).await;
    let root = std::path::Path::new(crate::test_path!("/work/a"));
    fx.fs.put(
        root,
        ".claude/settings.json",
        r#"{"permissions": {"deny": ["mcp__docs"]}}"#,
    );
    assert_eq!(
        code(&fx.core, refresh(json!({}))).await,
        ErrorCode::Forbidden
    );
    assert!(pending(&fx.core).await.is_empty());
    // Settings Ovra cannot read refuse too.
    fx.fs.put(root, ".claude/settings.json", "{not json");
    assert_eq!(
        code(&fx.core, refresh(json!({}))).await,
        ErrorCode::Forbidden
    );
    assert!(held(&fx.server.sent).is_empty());
}

#[tokio::test]
async fn a_session_ending_closes_every_origin_it_served_also_one_pushed_out() {
    let fx = fx().await;
    host(&fx.core).screen_shown(shown(&fx.server, "<p/>")).await;
    for _ in 0..50 {
        let mut next = shown(&fx.server, "<p/>");
        next.server = "maps".into();
        host(&fx.core).screen_shown(next).await;
    }
    assert!(list(&fx.core).await.iter().all(|s| s.server == "maps"));
    host(&fx.core).servers_closed();
    let mut closed = held(&fx.pages.closed).clone();
    closed.sort();
    assert_eq!(closed, ["s1/docs", "s1/maps"]);
}

#[tokio::test]
async fn input_too_large_is_not_passed_to_the_screen() {
    let fx = fx().await;
    let mut big = shown(&fx.server, "<p/>");
    big.input = json!({"text": "x".repeat(1024 * 1024 + 1)});
    host(&fx.core).screen_shown(big).await;
    let data = ok(
        &fx.core,
        json!({"method": "apps.data", "params": {"session": "s1", "screen": "1"}}),
    )
    .await;
    assert_eq!(
        serde_json::to_value(data).unwrap_or_default()["data"]["input"],
        json!({})
    );
}

#[tokio::test]
async fn servers_stopping_while_a_page_is_served_still_close_its_origin() {
    let fx = fx().await;
    let waiting = fx.pages.hold.lock().await;
    let core = fx.core.clone();
    let server = fx.server.clone();
    let showing =
        tokio::spawn(async move { host(&core).screen_shown(shown(&server, "<p/>")).await });
    // One thread: the screen's task runs until serving waits on `hold`.
    wait::settle().await;
    assert!(held(&fx.pages.served).is_empty());
    host(&fx.core).servers_closed();
    drop(waiting);
    showing.await.unwrap_or_else(|e| panic!("{e}"));
    // Closed when the servers stopped, and again once the late listener
    // started.
    assert_eq!(held(&fx.pages.closed).clone(), ["s1/docs", "s1/docs"]);
    assert!(list(&fx.core).await.is_empty());
}
