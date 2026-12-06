//! Public links to dev servers (`docs/specs/tunnels.md`).

use serde_json::json;

use super::{Fx, call, code, coordinator_and_worker, fx, fx_with, ok, person_starts};
use crate::fakes::FakeDevServers;
use crate::protocol::agents::{AgentsResponse, SessionId};
use crate::protocol::audit::AuditEvent;
use crate::protocol::audit::AuditRange;
use crate::protocol::permissions::PermissionsEvent;
use crate::protocol::policy::PolicyAction;
use crate::protocol::projects::ProjectId;
use crate::protocol::servers::{ServerId, ServerStatus, ServersResponse};
use crate::protocol::tunnels::TunnelsResponse;
use crate::protocol::{ErrorCode, Event, Response};
use crate::services::{AuditLog, ToolCaller, ToolRole};
use crate::tunnels::PUBLIC_LINK;

/// Answers the next public-link card.
async fn answer(
    f: &Fx,
    rx: &mut tokio::sync::broadcast::Receiver<Event>,
    decision: &str,
    always: bool,
) {
    loop {
        let Ok(Event::Permissions(PermissionsEvent::Requested(r))) = rx.recv().await else {
            continue;
        };
        assert_eq!(r.tool, PUBLIC_LINK);
        assert_eq!(r.title.as_deref(), Some("Open a public link to web?"));
        let answered = call(
            &f.core,
            json!({"method": "permissions.answer", "params": {
            "id": r.id, "decision": decision, "always": always}}),
        )
        .await;
        assert!(answered.is_ok(), "{answered:?}");
        return;
    }
}

/// Waits for the next card without answering it; answers its id.
async fn asked(rx: &mut tokio::sync::broadcast::Receiver<Event>) -> String {
    loop {
        if let Ok(Event::Permissions(PermissionsEvent::Requested(r))) = rx.recv().await {
            return r.id.0;
        }
    }
}

async fn links(f: &Fx) -> Vec<String> {
    match ok(
        &f.core,
        json!({"method": "tunnels.list", "params": {"project": "p1"}}),
    )
    .await
    {
        Response::Tunnels(TunnelsResponse::List(open)) => open.into_iter().map(|t| t.url).collect(),
        other => panic!("unexpected {other:?}"),
    }
}

/// Lets spawned watchers run until no link is left.
async fn until_no_links(f: &Fx) {
    for _ in 0..100 {
        if links(f).await.is_empty() {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("a link stayed open: {:?}", links(f).await);
}

/// A direct session of `p1` in the main checkout, as its IDE tools call.
async fn agent(f: &Fx, extra: serde_json::Value) -> ToolCaller {
    let mut params =
        json!({"project": "p1", "agent": "claude", "mode": "direct", "prompt": "look"});
    if let (Some(p), Some(e)) = (params.as_object_mut(), extra.as_object()) {
        p.extend(e.clone());
    }
    let Response::Agents(AgentsResponse::Session(info)) =
        ok(&f.core, json!({"method": "agents.start", "params": params})).await
    else {
        panic!("not started");
    };
    ToolCaller {
        session: SessionId(info.id.0),
        project: ProjectId("p1".into()),
        role: ToolRole::Worker,
    }
}

/// The person starts `web` on this computer and it becomes ready.
async fn web_on_host() -> (Fx, ServerId) {
    let mut dev = FakeDevServers::default();
    dev.no_sandbox = true;
    let f = fx_with(dev).await;
    let start = json!({"method": "servers.start", "params": {"project": "p1", "name": "web"}});
    let Response::Servers(ServersResponse::Confirm { definition }) = ok(&f.core, start).await
    else {
        panic!("not asked to confirm");
    };
    let confirm = json!({"method": "servers.start", "params": {
        "project": "p1", "name": "web", "confirm": definition}});
    let Response::Servers(ServersResponse::Server(info)) = ok(&f.core, confirm).await else {
        panic!("not started");
    };
    assert!(f.dev.report(&info.id, ServerStatus::Ready));
    (f, info.id)
}

fn link_audit(f: &Fx) -> Vec<String> {
    f.audit
        .list(&ProjectId("p1".into()), AuditRange::default(), 1000)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| match e.event {
            AuditEvent::PublicLinkOpened { url, .. } => Some(format!("opened {url}")),
            AuditEvent::PublicLinkClosed { url, why, .. } => Some(format!("closed {url} {why}")),
            _ => None,
        })
        .collect()
}

fn rule(f: &Fx, action: PolicyAction) {
    let mut policy = f
        .core
        .project_store()
        .policy(&ProjectId("p1".into()))
        .unwrap_or_default();
    policy.rules.push(crate::protocol::policy::PolicyRule {
        tool: PUBLIC_LINK.to_owned(),
        pattern: None,
        action,
        exact: false,
        from_approval: false,
        added_ms: None,
    });
    let set = f
        .core
        .project_store()
        .set_policy(&ProjectId("p1".into()), &policy);
    assert!(set.is_ok(), "{set:?}");
}

#[tokio::test]
async fn a_link_opens_after_the_persons_yes_and_always_allow_is_the_switch() {
    let (f, web) = web_on_host().await;
    let me = agent(&f, json!({})).await;
    let mut rx = f.core.subscribe();

    let (refused, ()) = tokio::join!(
        f.core.tunnel_open(&me, "web"),
        answer(&f, &mut rx, "deny", false)
    );
    assert_eq!(code(refused), ErrorCode::Forbidden);
    assert!(links(&f).await.is_empty());

    let (opened, ()) = tokio::join!(
        f.core.tunnel_open(&me, "web"),
        answer(&f, &mut rx, "allow", true)
    );
    let opened = opened.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(opened.url, "https://t1.example.test");
    assert_eq!(
        f.tunnels
            .open
            .lock()
            .map(|o| o.get(&opened.id).copied())
            .ok()
            .flatten(),
        Some(5173)
    );
    // Open already: the same link, no second program.
    let again = f.core.tunnel_open(&me, "web").await;
    assert_eq!(again.map(|t| t.id).ok(), Some(opened.id.clone()));

    let closed = f.core.tunnel_close(&me, "web").await;
    assert!(closed.is_ok(), "{closed:?}");
    assert!(links(&f).await.is_empty());

    // The switch is on now: no card.
    let second = f.core.tunnel_open(&me, "web").await;
    let second = second.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(links(&f).await, vec!["https://t2.example.test"]);
    // Its program stops on its own: forgotten.
    f.tunnels.end(&second.id);
    assert!(links(&f).await.is_empty());

    // The person's Stop.
    let third = f.core.tunnel_open(&me, "web").await;
    let third = third.unwrap_or_else(|e| panic!("{e}"));
    let stop = json!({"method": "tunnels.close", "params": {"project": "p1", "id": third.id}});
    ok(&f.core, stop).await;
    let gone = json!({"method": "tunnels.close", "params": {"project": "p1", "id": "9"}});
    assert_eq!(code(call(&f.core, gone).await), ErrorCode::NotFound);

    // The server stops: it closes.
    f.core.tunnel_open(&me, "web").await.ok();
    ok(
        &f.core,
        json!({"method": "servers.stop", "params": {"id": web.0, "grace_ms": 100}}),
    )
    .await;
    until_no_links(&f).await;
    assert_eq!(
        link_audit(&f),
        [
            "opened https://t1.example.test",
            "closed https://t1.example.test agent",
            "opened https://t2.example.test",
            "closed https://t2.example.test program",
            "opened https://t3.example.test",
            "closed https://t3.example.test person",
            "opened https://t4.example.test",
            "closed https://t4.example.test server",
        ]
    );
}

#[tokio::test]
async fn a_server_that_stops_while_the_card_waits_gets_no_link() {
    let (f, web) = web_on_host().await;
    let me = agent(&f, json!({})).await;
    let mut rx = f.core.subscribe();
    let stop_then_allow = async {
        let id = asked(&mut rx).await;
        let failed = ServerStatus::Failed {
            reason: "crashed".into(),
        };
        assert!(f.dev.report(&web, failed));
        while crate::servers::current(&f.core, &web).map(|s| s.status) == Some(ServerStatus::Ready)
        {
            tokio::task::yield_now().await;
        }
        let answered = call(
            &f.core,
            json!({"method": "permissions.answer", "params": {
            "id": id, "decision": "allow", "always": false}}),
        )
        .await;
        assert!(answered.is_ok(), "{answered:?}");
    };
    let (opened, ()) = tokio::join!(f.core.tunnel_open(&me, "web"), stop_then_allow);
    assert_eq!(code(opened), ErrorCode::Conflict);
    assert!(f.tunnels.open.lock().is_ok_and(|o| o.is_empty()));
    assert!(links(&f).await.is_empty());
}

#[tokio::test]
async fn a_deny_rule_wins_and_an_ask_rule_asks() {
    let (f, _) = web_on_host().await;
    let me = agent(&f, json!({})).await;
    rule(&f, PolicyAction::Auto);
    rule(&f, PolicyAction::Ask);
    let mut rx = f.core.subscribe();
    let (refused, ()) = tokio::join!(
        f.core.tunnel_open(&me, "web"),
        answer(&f, &mut rx, "deny", false)
    );
    assert_eq!(code(refused), ErrorCode::Forbidden);
    rule(&f, PolicyAction::Deny);
    // Refused without a card: no answer is given here.
    assert_eq!(
        code(f.core.tunnel_open(&me, "web").await),
        ErrorCode::Forbidden
    );
    // A rule with a match is refused: it would read as one server's.
    let with_match = crate::protocol::policy::PolicyRule {
        tool: PUBLIC_LINK.to_owned(),
        pattern: Some("web".into()),
        action: PolicyAction::Deny,
        exact: false,
        from_approval: false,
        added_ms: None,
    };
    assert!(crate::policy::check(&with_match).is_err());
}

#[tokio::test]
async fn bypass_opens_without_a_card_and_research_or_planning_never_do() {
    let (f, _) = web_on_host().await;
    let bypass = agent(&f, json!({"access": "bypass"})).await;
    let opened = f.core.tunnel_open(&bypass, "web").await;
    assert!(opened.is_ok(), "{opened:?}");
    super::stop_session(&f, &bypass.session.0).await;
    // Bypass skips the card, never the person's deny.
    rule(&f, PolicyAction::Deny);
    let denied = agent(&f, json!({"access": "bypass"})).await;
    assert_eq!(
        code(f.core.tunnel_open(&denied, "web").await),
        ErrorCode::Forbidden
    );
    super::stop_session(&f, &denied.session.0).await;

    rule(&f, PolicyAction::Auto);
    for extra in [json!({"mode": "research"}), json!({"plan_first": true})] {
        let me = agent(&f, extra).await;
        assert_eq!(
            code(f.core.tunnel_open(&me, "web").await),
            ErrorCode::Forbidden
        );
        super::stop_session(&f, &me.session.0).await;
    }
    assert!(links(&f).await.is_empty());
}

#[tokio::test]
async fn a_sessions_links_close_when_it_ends() {
    let (f, _) = web_on_host().await;
    rule(&f, PolicyAction::Auto);
    let me = agent(&f, json!({})).await;
    let opened = f.core.tunnel_open(&me, "web").await;
    assert!(opened.is_ok(), "{opened:?}");
    let run = f.core.sessions().find(&me.session, |s| s.run());
    super::stop_session(&f, &me.session.0).await;
    crate::servers::session_ended(&f.core, &me.session, run.unwrap_or_default());
    assert!(links(&f).await.is_empty());
}

#[tokio::test]
async fn a_server_in_the_sandbox_gets_no_link() {
    let f = fx().await;
    coordinator_and_worker(&f).await;
    let web = person_starts(&f, "web").await;
    assert!(f.dev.report(&web.id, ServerStatus::Ready));
    let me = agent(&f, json!({})).await;
    assert_eq!(
        code(f.core.tunnel_open(&me, "web").await),
        ErrorCode::Unavailable
    );
    assert!(f.tunnels.open.lock().is_ok_and(|o| o.is_empty()));
}

#[tokio::test]
async fn a_program_that_ends_before_its_link_is_kept_leaves_nothing() {
    let (f, _) = web_on_host().await;
    rule(&f, PolicyAction::Auto);
    if let Ok(mut at_once) = f.tunnels.end_at_once.lock() {
        *at_once = true;
    }
    let me = agent(&f, json!({})).await;
    assert_eq!(
        code(f.core.tunnel_open(&me, "web").await),
        ErrorCode::Conflict
    );
    assert!(links(&f).await.is_empty());
}
