//! Requests in full, conditions and storage, as CDP commands.

use ovra_services::fakes::wait;
use ovra_services::{Browser, ColorScheme, Conditions, StorageKind, StorageOp, Throttle};
use serde_json::json;

use super::setup;

fn event(method: &str, params: serde_json::Value) -> serde_json::Value {
    json!({"method": method, "params": params, "sessionId": "S1"})
}

#[tokio::test]
async fn a_request_comes_with_its_headers_and_bodies() {
    let s = setup();
    let page = s
        .open("s1", "http://localhost:5173/")
        .await
        .expect("open")
        .id;
    for e in [
        event(
            "Network.requestWillBeSent",
            json!({"requestId": "q1", "type": "Fetch", "documentURL": "http://localhost:5173/",
                "wallTime": 1_765_044_000.5, "timestamp": 10.0,
                "request": {"method": "POST", "url": "http://localhost:5173/api",
                    "headers": {"Content-Type": "application/json"}, "postData": "{\"a\":1}"}}),
        ),
        event(
            "Network.responseReceived",
            json!({"requestId": "q1", "response": {"status": 201, "mimeType": "application/json",
                "headers": {"content-type": "application/json"}}}),
        ),
        event(
            "Network.loadingFinished",
            json!({"requestId": "q1", "timestamp": 10.25}),
        ),
        event(
            "Network.requestWillBeSent",
            json!({"requestId": "q2", "type": "XHR", "documentURL": "http://localhost:5173/",
                "request": {"method": "PUT", "url": "http://localhost:5173/img", "hasPostData": true}}),
        ),
    ] {
        let _ = s.inject.send(e);
    }
    wait::until_async("both requests, the first answered", async || {
        s.browser.network(&page, 0, 10).map_or(0, |n| n.len()) >= 2
            && s.browser
                .request(&page, 1, false)
                .await
                .map(|r| r.took_ms)
                .ok()
                .flatten()
                .is_some()
    })
    .await;
    let whole = s.browser.request(&page, 1, true).await.expect("request 1");
    insta::assert_debug_snapshot!(whole);
    // Still running: no answer's body to read; its own body is asked for.
    let running = s.browser.request(&page, 2, true).await.expect("request 2");
    let body = running.request_body.expect("a body");
    assert_eq!(
        (body.binary, body.bytes, running.response_body),
        (true, 3, None)
    );
    let gone = s.browser.request(&page, 9, true).await;
    assert!(gone.is_err());
    let asked = s.sent(&["Network.get"]);
    assert_eq!(
        asked,
        [
            r#"Network.getResponseBody {"requestId":"q1"}"#,
            r#"Network.getRequestPostData {"requestId":"q2"}"#
        ]
    );
}

#[tokio::test]
async fn conditions_become_cdp_commands_and_marks_on_the_page() {
    let s = setup();
    let page = s
        .open("s1", "http://localhost:5173/")
        .await
        .expect("open")
        .id;
    s.sent(&[]);
    s.sink.take();
    let slow = Conditions {
        network: Some(Throttle::Slow3g),
        cpu: Some(4),
        color_scheme: Some(ColorScheme::Dark),
        reduced_motion: true,
        locale: Some("de-DE".into()),
        timezone: Some("Asia/Tokyo".into()),
        geolocation: Some((50.5, 30.5)),
    };
    s.browser.conditions(&page, slow).await.expect("conditions");
    let marks = s.browser.page(&page).expect("page").info().conditions;
    assert_eq!(marks.len(), 7);
    assert_eq!(s.sink.take(), ["page pg1 http://localhost:5173/ \"Demo\""]);
    s.browser
        .conditions(&page, Conditions::default())
        .await
        .expect("ended");
    let none = s.browser.page(&page).expect("page").info().conditions;
    assert!(none.is_empty());
    insta::assert_debug_snapshot!(s.sent(&["Network.", "Emulation.", "Browser."]));
}

#[tokio::test]
async fn storage_reads_sets_and_clears_for_the_pages_origin_only() {
    let s = setup();
    let page = s
        .open("s1", "http://localhost:5173/")
        .await
        .expect("open")
        .id;
    s.sent(&[]);
    let mut read = Vec::new();
    for op in [
        StorageOp::Get {
            kind: StorageKind::Cookies,
            key: Some("theme".into()),
        },
        StorageOp::Get {
            kind: StorageKind::LocalStorage,
            key: None,
        },
        StorageOp::Get {
            kind: StorageKind::Indexeddb,
            key: None,
        },
        StorageOp::Get {
            kind: StorageKind::Indexeddb,
            key: Some("shop/items".into()),
        },
        StorageOp::Set {
            kind: StorageKind::Cookies,
            key: "k".into(),
            value: "v".into(),
        },
        StorageOp::Set {
            kind: StorageKind::SessionStorage,
            key: "k".into(),
            value: "v".into(),
        },
        StorageOp::Clear {
            kind: StorageKind::Cookies,
        },
        StorageOp::Clear {
            kind: StorageKind::Indexeddb,
        },
    ] {
        let shown = format!("{op:?}");
        read.push(s.browser.storage(&page, op).await.expect(&shown));
    }
    insta::assert_debug_snapshot!((
        read,
        s.sent(&["Network.", "DOMStorage.", "IndexedDB.", "Storage."])
    ));
    let refused = s
        .browser
        .storage(
            &page,
            StorageOp::Set {
                kind: StorageKind::Indexeddb,
                key: "k".into(),
                value: "v".into(),
            },
        )
        .await;
    assert!(refused.is_err());
}

#[tokio::test]
async fn conditions_refused_halfway_go_back_to_the_browsers_own() {
    let s = setup();
    let page = s
        .open("s1", "http://localhost:5173/")
        .await
        .expect("open")
        .id;
    let set = |zone: &str| Conditions {
        network: Some(Throttle::Offline),
        timezone: Some(zone.into()),
        ..Conditions::default()
    };
    s.browser
        .conditions(&page, set("Asia/Tokyo"))
        .await
        .expect("set");
    s.sent(&[]);
    let refused = s.browser.conditions(&page, set("Foo/Bar")).await;
    assert!(refused.is_err());
    let marks = s.browser.page(&page).expect("page").info().conditions;
    assert!(marks.is_empty(), "{marks:?}");
    let sent = s.sent(&[
        "Network.emulateNetworkConditions",
        "Emulation.setTimezoneOverride",
    ]);
    assert_eq!(
        sent.last().map(String::as_str),
        Some(r#"Emulation.setTimezoneOverride {"timezoneId":""}"#)
    );
}
