//! Errors' stacks mapped through the page's source maps.

use base64::Engine as _;
use ovra_services::Browser;
use ovra_services::fakes::wait;
use ovra_services::protocol::browser::PageId;
use serde_json::{Value, json};

use super::{Setup, setup};

/// `app.js` line 1 column 1 comes from `src/cart.ts` line 41 column 5.
pub(super) const MAP: &str =
    r#"{"version":3,"sources":["webpack://app/./src/cart.ts"],"mappings":"AAwCI"}"#;

fn event(method: &str, params: Value) -> Value {
    json!({"method": method, "params": params, "sessionId": "S1"})
}

fn script(id: &str, map: &str) -> Value {
    event(
        "Debugger.scriptParsed",
        json!({"scriptId": id, "url": "http://localhost:5173/app.js", "sourceMapURL": map}),
    )
}

/// An error thrown in each of `scripts`, line 1 column 1.
fn thrown(scripts: &[&str]) -> Value {
    let frames: Vec<Value> = scripts
        .iter()
        .map(|id| json!({"functionName": "add", "scriptId": id, "url": "http://localhost:5173/app.js", "lineNumber": 0, "columnNumber": 0}))
        .collect();
    event(
        "Runtime.exceptionThrown",
        json!({"exceptionDetails": {"text": "Uncaught", "stackTrace": {"callFrames": frames}}}),
    )
}

async fn open(s: &Setup) -> PageId {
    s.open("s1", "http://localhost:5173/")
        .await
        .expect("open")
        .id
}

/// Where each frame of error `n` went, once mapping is done.
async fn places(s: &Setup, page: &PageId, n: u64) -> Vec<Option<String>> {
    wait::until_some(&format!("error {n} mapped"), || {
        let entries = s.browser.console(page, n - 1, 1).expect("console");
        let busy = s.browser.page(page).expect("page").mapping();
        let (Some(entry), false) = (entries.first(), busy) else {
            return None;
        };
        let places = entry.stack.iter().map(|f| {
            let p = f.source.as_ref()?;
            Some(format!("{}:{}:{}", p.path, p.line, p.column))
        });
        Some(places.collect())
    })
    .await
}

#[tokio::test]
async fn the_debugger_never_pauses_the_page_nor_keeps_sources() {
    let s = setup();
    open(&s).await;
    assert_eq!(
        s.sent(&["Debugger"]),
        [
            r#"Debugger.enable {"maxScriptsCacheSize":0}"#,
            r#"Debugger.setSkipAllPauses {"skip":true}"#
        ]
    );
}

#[tokio::test]
async fn stacks_map_through_maps_read_once_without_credentials() {
    let s = setup();
    let page = open(&s).await;
    let data = format!(
        "data:application/json;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(MAP.replace("cart", "data"))
    );
    for e in [
        script("1", "app.js.map"),
        script("2", "file:///etc/m.map"),
        script("3", &data),
        script("4", "gone.map"),
        script("5", "big.map"),
        thrown(&["1", "1", "2", "3", "4", "5", "6"]),
    ] {
        let _ = s.inject.send(e);
    }
    let mapped = places(&s, &page, 1).await;
    assert_eq!(
        mapped,
        [
            Some("src/cart.ts:41:5".into()),
            Some("src/cart.ts:41:5".into()),
            None,
            Some("src/data.ts:41:5".into()),
            None,
            None,
            None
        ]
    );
    let _ = s.inject.send(thrown(&["1"]));
    assert_eq!(
        places(&s, &page, 2).await,
        [Some("src/cart.ts:41:5".into())]
    );
    insta::assert_debug_snapshot!(s.sent(&["Network.load", "IO."]));
}

#[tokio::test]
async fn a_new_document_or_script_forgets_old_maps() {
    let s = setup();
    let page = open(&s).await;
    for e in [script("1", "app.js.map"), script("1", ""), thrown(&["1"])] {
        let _ = s.inject.send(e);
    }
    assert_eq!(places(&s, &page, 1).await, [None]);
    for e in [
        script("1", "app.js.map"),
        event("Runtime.executionContextsCleared", json!({})),
        thrown(&["1"]),
    ] {
        let _ = s.inject.send(e);
    }
    assert_eq!(places(&s, &page, 2).await, [None]);
}

#[tokio::test]
async fn one_map_read_at_a_time_and_sixteen_stacks_wait() {
    let s = setup();
    let page = open(&s).await;
    let _ = s.inject.send(script("1", "slow.map"));
    let _ = s.inject.send(thrown(&["1"]));
    s.until("IO.read").await;
    for _ in 0..19 {
        let _ = s.inject.send(thrown(&["1"]));
    }
    wait::until("20 console entries", || {
        s.browser.console(&page, 0, 100).expect("console").len() >= 20
    })
    .await;
    s.release.notify_one();
    let mut mapped = Vec::new();
    for n in 1..=20 {
        mapped.push(places(&s, &page, n).await[0].is_some());
    }
    // The first in flight, sixteen waiting, the rest left as they were.
    assert_eq!(mapped, [[true; 17].as_slice(), &[false; 3]].concat());
    assert_eq!(s.sent(&["Network.load"]).len(), 1);
}

#[tokio::test]
async fn a_map_read_for_the_last_document_is_not_kept() {
    let s = setup();
    let page = open(&s).await;
    let _ = s.inject.send(script("1", "slow.map"));
    let _ = s.inject.send(thrown(&["1"]));
    s.until("IO.read").await;
    for e in [
        event("Runtime.executionContextsCleared", json!({})),
        script("1", "slow.map"),
    ] {
        let _ = s.inject.send(e);
    }
    s.release.notify_one();
    assert_eq!(
        places(&s, &page, 1).await,
        [Some("src/cart.ts:41:5".into())]
    );
    // Read again for the new document, not taken from the old one.
    let _ = s.inject.send(thrown(&["1"]));
    s.release.notify_one();
    assert_eq!(
        places(&s, &page, 2).await,
        [Some("src/cart.ts:41:5".into())]
    );
    assert_eq!(s.sent(&["Network.load"]).len(), 2);
}

/// Hovers `e5` until it fails, answering why.
async fn forgotten(s: &Setup, page: &PageId) -> String {
    let hover = || ovra_services::PageAction::Hover {
        target: "e5".into(),
    };
    wait::until_some_async("the refs forgotten", async || {
        s.browser.act(page, hover()).await.err().map(|e| e.message)
    })
    .await
}

#[tokio::test]
async fn a_new_document_forgets_the_refs_and_numbers_on() {
    let s = setup();
    let page = open(&s).await;
    let tree = s
        .browser
        .snapshot(&page, None, None)
        .await
        .expect("snapshot");
    assert!(tree.contains("[ref=e5]"), "{tree}");
    // A frame's session's event leaves them: an error after it, on the
    // page's session, is heard only once it was handled.
    let _ = s.inject.send(
        json!({"method": "Target.attachedToTarget", "sessionId": "S1", "params": {
            "sessionId": "F1", "waitingForDebugger": true,
            "targetInfo": {"targetId": "IF1", "type": "iframe"},
        }}),
    );
    s.until("F1 Runtime.runIfWaitingForDebugger").await;
    let frame =
        json!({"method": "Runtime.executionContextsCleared", "params": {}, "sessionId": "F1"});
    for e in [frame, thrown(&[])] {
        let _ = s.inject.send(e);
    }
    wait::until("the error after it", || {
        !s.browser.console(&page, 0, 10).expect("console").is_empty()
    })
    .await;
    let hover = ovra_services::PageAction::Hover {
        target: "e5".into(),
    };
    s.browser.act(&page, hover).await.expect("still e5");
    // The page's own forgets them.
    let _ = s
        .inject
        .send(event("Runtime.executionContextsCleared", json!({})));
    assert_eq!(
        forgotten(&s, &page).await,
        "e5 is not a ref of this page: take a new snapshot"
    );
    assert_eq!(s.browser.changes(&page).await.expect("changes"), None);
    let tree = s.browser.snapshot(&page, None, None).await.expect("again");
    assert!(
        tree.starts_with("- RootWebArea \"Demo\" [ref=e7]"),
        "{tree}"
    );
}

#[tokio::test]
async fn a_tree_read_across_a_new_document_is_refused() {
    let s = setup();
    let page = open(&s).await;
    s.browser
        .snapshot(&page, None, None)
        .await
        .expect("snapshot");
    s.hold_tree
        .store(true, std::sync::atomic::Ordering::Relaxed);
    s.sent(&[]);
    let reading = s.browser.snapshot(&page, None, None);
    let meanwhile = async {
        s.until("Accessibility.getFullAXTree").await;
        let _ = s
            .inject
            .send(event("Runtime.executionContextsCleared", json!({})));
        forgotten(&s, &page).await;
        s.release_tree.notify_one();
    };
    let (read, ()) = tokio::join!(reading, meanwhile);
    assert_eq!(
        read.err().map(|e| e.message).as_deref(),
        Some("the page loaded a new document meanwhile: take a new snapshot")
    );
    s.hold_tree
        .store(false, std::sync::atomic::Ordering::Relaxed);
    let tree = s.browser.snapshot(&page, None, None).await.expect("again");
    assert!(
        tree.starts_with("- RootWebArea \"Demo\" [ref=e7]"),
        "{tree}"
    );
}
