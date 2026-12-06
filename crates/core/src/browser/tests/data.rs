//! `browser_request`, `browser_har`, `browser_conditions` and
//! `browser_storage` in the core.

use serde_json::json;

use super::{fx, next, ok, open, ready_web};
use crate::protocol::ErrorCode;
use crate::protocol::agents::SessionId;
use crate::protocol::browser::{BrowserEvent, PageId};
use crate::protocol::projects::ProjectId;
use crate::services::{
    Body, ColorScheme, Conditions, NetworkEntry, RequestDetail, StorageKind, StorageOp, Throttle,
    ToolCaller, ToolRole,
};

fn caller(session: &str) -> ToolCaller {
    ToolCaller {
        session: SessionId(session.into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Worker,
    }
}

fn detail(n: u64) -> RequestDetail {
    let pair = |n: &str, v: &str| (n.to_owned(), v.to_owned());
    RequestDetail {
        entry: NetworkEntry {
            n,
            method: "POST".into(),
            url: "http://localhost:5173/api/login".into(),
            status: Some(200),
            error: None,
        },
        resource: "Fetch".into(),
        sender: "http://localhost:5173/".into(),
        request_headers: vec![
            pair("Authorization", "Bearer secret"),
            pair("Proxy-Authorization", "Basic bridge"),
            pair("Cookie", "sid=1"),
            pair("X-Auth-Token", "t"),
            pair("Accept", "application/json"),
        ],
        response_headers: vec![
            pair("set-cookie", "sid=2"),
            pair("content-type", "application/json"),
        ],
        mime_type: "application/json".into(),
        started_ms: Some(1),
        took_ms: Some(12),
        request_body: Some(Body {
            text: "{\"user\":\"a\"}".into(),
            bytes: 12,
            ..Body::default()
        }),
        response_body: Some(Body {
            text: "{}".into(),
            bytes: 2,
            ..Body::default()
        }),
    }
}

async fn page_with_requests(f: &super::Fx) -> PageId {
    ready_web(f).await;
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    f.browser.with_page(&page, |p| {
        p.network = vec![detail(1).entry, detail(2).entry];
        p.requests = vec![detail(1), detail(2)];
    });
    page
}

fn type_on(page: &PageId) -> serde_json::Value {
    let key = json!({"kind": "key_down", "key": "a", "code": "KeyA", "text": "a", "modifiers": 0});
    json!({"method": "browser.input", "params": {"page": page, "event": key}})
}

fn script_asked(event: crate::protocol::Event) -> Option<String> {
    match event {
        crate::protocol::Event::Browser(BrowserEvent::NavigationAsked {
            origin,
            script: true,
            ..
        }) => Some(origin),
        _ => None,
    }
}

#[tokio::test]
async fn a_request_comes_whole_with_its_credentials_hidden() {
    let f = fx(true).await;
    let page = page_with_requests(&f).await;
    let me = caller("s1");
    let found = f.core.browser_request(&me, &page, 2).await;
    let found = found.unwrap_or_else(|e| panic!("{e}"));
    let values: Vec<&str> = found
        .request_headers
        .iter()
        .chain(&found.response_headers)
        .map(|(_, v)| v.as_str())
        .collect();
    assert_eq!(
        values,
        [
            "(hidden)",
            "(hidden)",
            "(hidden)",
            "(hidden)",
            "application/json",
            "(hidden)",
            "application/json"
        ]
    );
    assert_eq!(
        found.request_body.map(|b| b.text).as_deref(),
        Some("{\"user\":\"a\"}")
    );

    // The HAR list has headers, hidden the same way, and no bodies.
    let listed = f.core.browser_requests(&me, &page, 0, 10).await;
    let listed = listed.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(listed.len(), 2);
    assert!(
        listed
            .iter()
            .all(|r| r.response_body.is_none() && r.request_body.is_none())
    );
    assert_eq!(listed[0].request_headers[0].1, "(hidden)");

    let other = caller("s9");
    let refused = f.core.browser_request(&other, &page, 1).await;
    assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::NotFound));
}

#[tokio::test]
async fn bodies_and_storage_ask_where_the_person_typed() {
    let f = fx(true).await;
    let page = page_with_requests(&f).await;
    let me = caller("s1");
    ok(&f.core, type_on(&page)).await;
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let (me2, page2) = (me.clone(), page.clone());
    let running = tokio::spawn(async move { core.browser_request(&me2, &page2, 1).await });
    let origin = next(&mut rx, script_asked).await;
    let deny = json!({"method": "browser.answer_navigation", "params": {
        "page": page, "origin": origin, "allow": false, "script": true}});
    ok(&f.core, deny).await;
    let refused = running.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    // The same answer holds for storage, which never reached the page.
    let get = StorageOp::Get {
        kind: StorageKind::Cookies,
        key: None,
    };
    let stored = f.core.browser_storage(&me, &page, get).await;
    assert_eq!(stored.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    assert_eq!(f.browser.page(&page).map(|p| p.storage_ops.len()), Some(0));
    // The HAR has no bodies: it does not ask.
    assert!(f.core.browser_requests(&me, &page, 0, 10).await.is_ok());
}

#[tokio::test]
async fn storage_reads_and_sets_where_nobody_typed() {
    let f = fx(true).await;
    let page = page_with_requests(&f).await;
    let me = caller("s1");
    let set = StorageOp::Set {
        kind: StorageKind::LocalStorage,
        key: "cart".into(),
        value: "[1]".into(),
    };
    let done = f.core.browser_storage(&me, &page, set).await;
    assert_eq!(done.ok().as_deref(), Some(""));
    let get = StorageOp::Get {
        kind: StorageKind::LocalStorage,
        key: Some("cart".into()),
    };
    let read = f.core.browser_storage(&me, &page, get).await;
    assert_eq!(read.ok().as_deref(), Some("{\"cart\":\"[1]\"}"));
}

#[tokio::test]
async fn conditions_show_on_the_page_until_they_end() {
    let f = fx(true).await;
    let page = page_with_requests(&f).await;
    let me = caller("s1");
    let mut rx = f.core.subscribe();
    let slow = Conditions {
        network: Some(Throttle::Slow3g),
        cpu: Some(4),
        color_scheme: Some(ColorScheme::Dark),
        reduced_motion: true,
        locale: Some("de-DE".into()),
        timezone: Some("Asia/Tokyo".into()),
        geolocation: Some((50.45, 30.52)),
    };
    let after = f.core.browser_conditions(&me, &page, slow).await;
    let after = after.unwrap_or_else(|e| panic!("{e}"));
    let marks = [
        "Slow 3G",
        "CPU 4x slower",
        "Dark",
        "Reduced motion",
        "de-DE",
        "Asia/Tokyo",
        "Location",
    ];
    assert_eq!(after.conditions, marks);
    let shown = next(&mut rx, |e| match e {
        crate::protocol::Event::Browser(BrowserEvent::Pages { pages, .. }) => {
            pages.into_iter().next().map(|p| p.conditions)
        }
        _ => None,
    })
    .await;
    assert_eq!(shown, marks);
    let ended = f
        .core
        .browser_conditions(&me, &page, Conditions::default())
        .await;
    assert_eq!(ended.map(|p| p.conditions).ok(), Some(Vec::new()));
}

#[tokio::test]
async fn a_body_sent_where_the_person_typed_asks_after_the_page_moved_on() {
    let f = fx(true).await;
    let page = page_with_requests(&f).await;
    let me = caller("s1");
    ok(&f.core, type_on(&page)).await;
    let away = crate::services::PageAction::Navigate {
        url: "http://127.0.0.1:5173/home".into(),
    };
    let moved = f.core.browser_act(&me, &page, away).await;
    assert!(moved.is_ok(), "{moved:?}");
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let (me2, page2) = (me.clone(), page.clone());
    let running = tokio::spawn(async move { core.browser_request(&me2, &page2, 1).await });
    let origin = next(&mut rx, script_asked).await;
    assert_eq!(origin, "http://localhost:5173");
    let deny = json!({"method": "browser.answer_navigation", "params": {
        "page": page, "origin": origin, "allow": false, "script": true}});
    ok(&f.core, deny).await;
    let refused = running.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Forbidden));
}

#[tokio::test]
async fn cookie_values_are_hidden_like_cookie_headers() {
    let f = fx(true).await;
    let page = page_with_requests(&f).await;
    let me = caller("s1");
    f.browser.with_page(&page, |p| {
        p.stored.insert("sid".into(), "secret".into());
    });
    let get = StorageOp::Get {
        kind: StorageKind::Cookies,
        key: None,
    };
    let read = f.core.browser_storage(&me, &page, get).await;
    assert_eq!(
        read.ok().as_deref(),
        Some("[{\"name\":\"sid\",\"value\":\"(hidden)\"}]")
    );
}
