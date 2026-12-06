//! `browser_request`, `browser_har`, `browser_conditions` and
//! `browser_storage` and `browser_profile` as an agent calls them.

use ovra_core::protocol::browser::PageId;
use ovra_core::services::{
    Body, ColorScheme, NetworkEntry, RequestDetail, StorageKind, StorageOp, Throttle, ToolRole,
};
use serde_json::json;

use super::browser::browsing;
use super::{caller, parsed, tool};

async fn run(core: &ovra_core::Core, name: &str, arguments: serde_json::Value) -> String {
    let (text, error) = tool(core, caller(ToolRole::Worker), name, arguments).await;
    assert!(!error, "{name}: {text}");
    text
}

async fn refused(core: &ovra_core::Core, name: &str, arguments: serde_json::Value) -> String {
    let (text, error) = tool(core, caller(ToolRole::Worker), name, arguments).await;
    assert!(error, "{name}: {text}");
    text
}

fn request(n: u64) -> RequestDetail {
    let pair = |n: &str, v: &str| (n.to_owned(), v.to_owned());
    RequestDetail {
        entry: NetworkEntry {
            n,
            method: "GET".into(),
            url: format!("http://localhost:5173/api/{n}"),
            status: Some(200),
            error: None,
        },
        resource: "Fetch".into(),
        sender: "http://localhost:5173/".into(),
        request_headers: vec![
            pair("Cookie", "sid=1"),
            pair("Accept", "a"),
            pair("Accept", "b"),
        ],
        response_headers: vec![pair("content-type", "application/json")],
        mime_type: "application/json".into(),
        started_ms: Some(1_765_044_000_000),
        took_ms: Some(30),
        request_body: None,
        response_body: Some(Body {
            text: "[1,2]".into(),
            bytes: 5,
            ..Body::default()
        }),
    }
}

#[tokio::test]
async fn an_agent_reads_requests_whole_and_as_a_har() {
    let (core, browser) = browsing().await;
    run(
        &core,
        "browser_open",
        json!({"url": "http://localhost:5173/"}),
    )
    .await;
    browser.with_page(&PageId("pg1".into()), |p| {
        p.network = vec![request(1).entry, request(2).entry];
        p.requests = vec![request(1), request(2)];
    });
    let one = parsed(&run(&core, "browser_request", json!({"page_id": "pg1", "n": 2})).await);
    insta::assert_json_snapshot!(one);
    let har = parsed(&run(&core, "browser_har", json!({"page_id": "pg1", "limit": 1})).await);
    insta::assert_json_snapshot!(har);
    let gone = refused(&core, "browser_request", json!({"page_id": "pg1", "n": 9})).await;
    assert!(gone.contains("request 9"), "{gone}");
    let many = refused(
        &core,
        "browser_har",
        json!({"page_id": "pg1", "limit": 501}),
    )
    .await;
    assert!(many.contains("1 to 500"), "{many}");
}

#[tokio::test]
async fn an_agent_sets_conditions_and_they_are_checked() {
    let (core, browser) = browsing().await;
    run(
        &core,
        "browser_open",
        json!({"url": "http://localhost:5173/"}),
    )
    .await;
    let set = json!({"page_id": "pg1", "network": "slow_3g", "color_scheme": "dark",
        "latitude": 50.45, "longitude": 30.52});
    let answer = parsed(&run(&core, "browser_conditions", set).await);
    assert_eq!(answer["conditions"], json!(["Slow 3G", "Dark", "Location"]));
    let held = browser
        .page(&PageId("pg1".into()))
        .map(|p| p.conditions)
        .unwrap_or_default();
    assert_eq!(
        (held.network, held.color_scheme, held.geolocation),
        (
            Some(Throttle::Slow3g),
            Some(ColorScheme::Dark),
            Some((50.45, 30.52))
        )
    );
    for (arguments, refusal) in [
        (json!({"page_id": "pg1", "cpu": 1}), "2 to 20"),
        (json!({"page_id": "pg1", "locale": "de DE"}), "language tag"),
        (json!({"page_id": "pg1", "timezone": "../etc"}), "IANA"),
        (json!({"page_id": "pg1", "latitude": 1.0}), "together"),
        (
            json!({"page_id": "pg1", "latitude": 91.0, "longitude": 0.0}),
            "-90 to 90",
        ),
    ] {
        let text = refused(&core, "browser_conditions", arguments).await;
        assert!(text.contains(refusal), "{refusal}: {text}");
    }
    let ended = parsed(&run(&core, "browser_conditions", json!({"page_id": "pg1"})).await);
    assert_eq!(ended["conditions"], json!([]));
}

#[tokio::test]
async fn an_agent_uses_the_pages_storage_within_its_rules() {
    let (core, browser) = browsing().await;
    run(
        &core,
        "browser_open",
        json!({"url": "http://localhost:5173/"}),
    )
    .await;
    let set = json!({"page_id": "pg1", "action": "set", "kind": "local_storage", "key": "k", "value": "v"});
    assert_eq!(
        parsed(&run(&core, "browser_storage", set).await)["done"],
        true
    );
    let get = json!({"page_id": "pg1", "action": "get", "kind": "local_storage"});
    let read = parsed(&run(&core, "browser_storage", get).await);
    assert_eq!(
        read["stored"],
        "<untrusted origin=\"http://localhost:5173\">{\"k\":\"v\"}</untrusted>"
    );
    for (arguments, refusal) in [
        (
            json!({"page_id": "pg1", "action": "set", "kind": "indexeddb", "key": "k", "value": "v"}),
            "set works for",
        ),
        (
            json!({"page_id": "pg1", "action": "set", "kind": "cookies", "key": "k"}),
            "a key and a value",
        ),
        (
            json!({"page_id": "pg1", "action": "clear", "kind": "cookies", "key": "k"}),
            "clear takes no key",
        ),
        (
            json!({"page_id": "pg1", "action": "get", "kind": "cookies", "key": "k".repeat(1001)}),
            "1000",
        ),
        (
            json!({"page_id": "pg1", "action": "get", "kind": "cookies", "key": ""}),
            "1 to 1000",
        ),
    ] {
        let text = refused(&core, "browser_storage", arguments).await;
        assert!(text.contains(refusal), "{refusal}: {text}");
    }
    let clear = json!({"page_id": "pg1", "action": "clear", "kind": "cookies"});
    run(&core, "browser_storage", clear).await;
    let ops = browser
        .page(&PageId("pg1".into()))
        .map(|p| p.storage_ops)
        .unwrap_or_default();
    assert_eq!(
        ops.last(),
        Some(&StorageOp::Clear {
            kind: StorageKind::Cookies
        })
    );
}

#[tokio::test]
async fn console_lines_carry_their_stack_in_the_original_files() {
    use ovra_core::protocol::browser::{SourcePlace, StackFrame};
    let (core, browser) = browsing().await;
    run(
        &core,
        "browser_open",
        json!({"url": "http://localhost:5173/"}),
    )
    .await;
    let frame = |function: &str, source: Option<SourcePlace>| StackFrame {
        function: function.into(),
        url: "http://localhost:5173/assets/app.js".into(),
        line: 2,
        column: 3,
        source,
    };
    browser.with_page(&PageId("pg1".into()), |p| {
        p.console = vec![ovra_core::services::ConsoleEntry {
            n: 1,
            level: "error".into(),
            text: "Error: no cart".into(),
            stack: vec![
                frame(
                    "add",
                    Some(SourcePlace {
                        path: "src/cart.ts".into(),
                        line: 41,
                        column: 5,
                    }),
                ),
                frame("", None),
            ],
        }];
    });
    let read = parsed(&run(&core, "browser_console", json!({"page_id": "pg1"})).await);
    assert_eq!(
        read["messages"],
        "<untrusted origin=\"http://localhost:5173\">1 [error] Error: no cart\n    at add (src/cart.ts:41:5)\n    at http://localhost:5173/assets/app.js:2:3</untrusted>"
    );
}

#[tokio::test]
async fn a_profile_lists_functions_in_the_original_files() {
    let (core, _browser) = browsing().await;
    run(
        &core,
        "browser_open",
        json!({"url": "http://localhost:5173/"}),
    )
    .await;
    let cpu = parsed(
        &run(
            &core,
            "browser_profile",
            json!({"page_id": "pg1", "kind": "cpu"}),
        )
        .await,
    );
    assert_eq!(
        cpu,
        json!({"took_ms": 3000, "functions": "<untrusted origin=\"http://localhost:5173\">own ms, with calls ms, function (place)\n120, 300, add (src/cart.ts:41:5)</untrusted>"})
    );
    let heap = run(
        &core,
        "browser_profile",
        json!({"page_id": "pg1", "kind": "heap", "seconds": 1}),
    )
    .await;
    let heap = parsed(&heap);
    assert_eq!(
        (
            heap["took_ms"].as_u64(),
            heap["heap"]["used_bytes"].as_u64()
        ),
        (Some(1000), Some(4_000_000))
    );
    for seconds in [0, 31] {
        let text = refused(
            &core,
            "browser_profile",
            json!({"page_id": "pg1", "kind": "cpu", "seconds": seconds}),
        )
        .await;
        assert!(text.contains("seconds is 1 to 30"), "{text}");
    }
}

#[tokio::test]
async fn the_component_tree_is_for_workers_and_comes_wrapped() {
    let (core, browser) = browsing().await;
    run(
        &core,
        "browser_open",
        json!({"url": "http://localhost:5173/"}),
    )
    .await;
    let tree = parsed(
        &run(
            &core,
            "browser_components",
            json!({"page_id": "pg1", "query": "Cart"}),
        )
        .await,
    );
    let wrapped = tree["components"].as_str().unwrap_or_default();
    assert!(
        wrapped.starts_with("<untrusted origin=\"http://localhost:5173\">"),
        "{wrapped}"
    );
    let scripts = browser
        .page(&PageId("pg1".into()))
        .map(|p| p.scripts)
        .unwrap_or_default();
    assert!(
        scripts
            .iter()
            .any(|s| s.ends_with("return components(\"Cart\", 30);"))
    );
    for (arguments, says) in [
        (json!({"page_id": "pg1", "depth": 0}), "depth is 1 to 100"),
        (
            json!({"page_id": "pg1", "query": "x".repeat(101)}),
            "100 characters at most",
        ),
    ] {
        let text = refused(&core, "browser_components", arguments).await;
        assert!(text.contains(says), "{text}");
    }
    let (text, error) = tool(
        &core,
        caller(ToolRole::Coordinator),
        "browser_components",
        json!({"page_id": "pg1"}),
    )
    .await;
    assert!(error, "{text}");
}
