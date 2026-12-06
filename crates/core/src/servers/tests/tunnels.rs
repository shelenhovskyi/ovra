//! Public links to dev servers (`docs/specs/tunnels.md`).

use serde_json::json;

use super::{Fx, call, caller, code, coordinator_and_worker, fx, fx_with, ok, person_starts};
use crate::fakes::FakeDevServers;
use crate::protocol::permissions::PermissionsEvent;
use crate::protocol::tunnels::{TunnelId, TunnelsResponse};
use crate::protocol::{ErrorCode, Event, Response};
use crate::services::ToolRole;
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

async fn person_confirms(f: &Fx) {
    let web = person_confirms_starting(f).await;
    assert!(
        f.dev
            .report(&web, crate::protocol::servers::ServerStatus::Ready)
    );
}

async fn person_confirms_starting(f: &Fx) -> crate::protocol::servers::ServerId {
    let start = json!({"method": "servers.start", "params": {"project": "p1", "name": "web"}});
    let Response::Servers(crate::protocol::servers::ServersResponse::Confirm { definition }) =
        ok(&f.core, start).await
    else {
        panic!("not asked to confirm");
    };
    match ok(
        &f.core,
        json!({"method": "servers.start", "params": {
        "project": "p1", "name": "web", "confirm": definition}}),
    )
    .await
    {
        Response::Servers(crate::protocol::servers::ServersResponse::Server(info)) => info.id,
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn a_link_opens_after_the_persons_yes_and_always_allow_is_the_switch() {
    let mut dev = FakeDevServers::default();
    dev.no_sandbox = true;
    let f = fx_with(dev).await;
    coordinator_and_worker(&f).await;
    let me = caller("s1", ToolRole::Coordinator);
    assert_eq!(
        code(f.core.tunnel_open(&me, "web").await),
        ErrorCode::NotFound
    );
    person_confirms(&f).await;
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
    let again = f
        .core
        .tunnel_open(&me, "web")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(again.id, opened.id);

    f.core
        .tunnel_close(&me, "web")
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(links(&f).await.is_empty());
    // The switch is on now: no card.
    let second = f
        .core
        .tunnel_open(&me, "web")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(links(&f).await, vec!["https://t2.example.test"]);

    // Its program stops on its own: forgotten.
    f.tunnels.end(&second.id);
    assert!(links(&f).await.is_empty());

    // The person's Stop, and a server that stops, close it too.
    let third = f
        .core
        .tunnel_open(&me, "web")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let stop = json!({"method": "tunnels.close", "params": {"project": "p1", "id": third.id}});
    ok(&f.core, stop).await;
    assert_eq!(
        f.tunnels.closed.lock().map(|c| c.len()).unwrap_or_default(),
        2
    );
    let gone = json!({"method": "tunnels.close", "params": {"project": "p1", "id": "9"}});
    assert_eq!(code(call(&f.core, gone).await), ErrorCode::NotFound);

    let fourth = f
        .core
        .tunnel_open(&me, "web")
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let web = f
        .core
        .server_list(&me)
        .await
        .unwrap_or_else(|e| panic!("{e}"))
        .servers;
    ok(
        &f.core,
        json!({"method": "servers.stop", "params": {"id": web[0].id.0, "grace_ms": 100}}),
    )
    .await;
    for _ in 0..100 {
        if links(&f).await.is_empty() {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert!(links(&f).await.is_empty());
    let closed = f
        .tunnels
        .closed
        .lock()
        .map(|c| c.clone())
        .unwrap_or_default();
    assert_eq!(closed.last(), Some(&fourth.id));
    assert_ne!(fourth.id, TunnelId("1".into()));
}

#[tokio::test]
async fn a_server_in_the_sandbox_gets_no_link() {
    let f = fx().await;
    coordinator_and_worker(&f).await;
    let web = person_starts(&f, "web").await;
    assert!(
        f.dev
            .report(&web.id, crate::protocol::servers::ServerStatus::Ready)
    );
    let me = caller("s1", ToolRole::Coordinator);
    assert_eq!(
        code(f.core.tunnel_open(&me, "web").await),
        ErrorCode::Unavailable
    );
    assert!(f.tunnels.open.lock().is_ok_and(|o| o.is_empty()));
}
