//! `browser_hover` and the other tools that act past a click, point
//! something out to the person or size the page.

use ovra_core::protocol::browser::PageId;
use ovra_core::services::{PageAction, ToolRole, Viewport};
use serde_json::json;

use super::browser::browsing;
use super::{caller, parsed, tool};

async fn run(core: &ovra_core::Core, name: &str, arguments: serde_json::Value) -> String {
    let (text, error) = tool(core, caller(ToolRole::Worker), name, arguments).await;
    assert!(!error, "{name}: {text}");
    text
}

#[tokio::test]
async fn an_agent_hovers_taps_scrolls_drags_chooses_points_and_resizes() {
    let (core, browser) = browsing().await;
    let opened = json!({"url": "http://localhost:5173/", "device": "phone", "height": 700});
    run(&core, "browser_open", opened).await;
    for (name, arguments) in [
        ("browser_hover", json!({"page_id": "pg1", "ref": "e1"})),
        ("browser_tap", json!({"page_id": "pg1", "ref": "e2"})),
        ("browser_scroll", json!({"page_id": "pg1", "dy": 400})),
        (
            "browser_drag",
            json!({"page_id": "pg1", "from": "e3", "to": "e4"}),
        ),
        (
            "browser_select",
            json!({"page_id": "pg1", "ref": "e5", "values": ["Kyiv"]}),
        ),
        (
            "browser_point",
            json!({"page_id": "pg1", "ref": "e6", "note": "This one is cut off"}),
        ),
        ("browser_point", json!({"page_id": "pg1"})),
        ("browser_resize", json!({"page_id": "pg1", "width": 1000})),
    ] {
        let answer = run(&core, name, arguments).await;
        assert_eq!(parsed(&answer)["page_id"], "pg1", "{name}");
    }
    let actions = browser
        .page(&PageId("pg1".into()))
        .map(|p| p.actions)
        .unwrap_or_default();
    let phone = Viewport {
        height: 700,
        ..Viewport::named("phone").unwrap_or_else(|| panic!("no phone"))
    };
    let desktop = Viewport {
        width: 1000,
        ..Viewport::named("desktop").unwrap_or_else(|| panic!("no desktop"))
    };
    assert_eq!(
        actions,
        [
            PageAction::Emulate(phone),
            PageAction::Hover {
                target: "e1".into()
            },
            PageAction::Tap {
                target: "e2".into()
            },
            PageAction::Scroll {
                target: None,
                dx: 0,
                dy: 400
            },
            PageAction::Drag {
                from: "e3".into(),
                to: "e4".into()
            },
            PageAction::Select {
                target: "e5".into(),
                values: vec!["Kyiv".into()]
            },
            PageAction::Point {
                target: Some("e6".into()),
                note: "This one is cut off".into()
            },
            PageAction::Point {
                target: None,
                note: String::new()
            },
            PageAction::Emulate(desktop),
        ]
    );
}

#[tokio::test]
async fn the_new_browser_tools_refuse_bad_arguments() {
    let (core, _browser) = browsing().await;
    run(
        &core,
        "browser_open",
        json!({"url": "http://localhost:5173/"}),
    )
    .await;
    let long = "x".repeat(281);
    for (name, arguments, refusal) in [
        (
            "browser_open",
            json!({"url": "http://localhost:5173/", "device": "watch"}),
            "watch is not a device",
        ),
        (
            "browser_resize",
            json!({"page_id": "pg1", "width": 5000}),
            "1 to 4096",
        ),
        (
            "browser_select",
            json!({"page_id": "pg1", "ref": "e1", "values": []}),
            "1 to 100 values",
        ),
        (
            "browser_point",
            json!({"page_id": "pg1", "ref": "e1", "note": long}),
            "280 characters at most",
        ),
        (
            "browser_select",
            json!({"page_id": "pg1", "ref": "e1", "values": ["x".repeat(1001)]}),
            "1000 characters at most",
        ),
        (
            "browser_scroll",
            json!({"page_id": "pg1", "dy": 20001}),
            "within 20000",
        ),
        (
            "browser_scroll",
            json!({"page_id": "pg1", "dx": i32::MIN}),
            "within 20000",
        ),
        (
            "browser_point",
            json!({"page_id": "pg1", "ref": "e1", "note": "ok\u{202e}"}),
            "hide text",
        ),
        (
            "browser_drag",
            json!({"page_id": "pg1", "from": "e1"}),
            "missing field `to`",
        ),
        (
            "browser_hover",
            json!({"page_id": "pg9", "ref": "e1"}),
            "page pg9 not found",
        ),
    ] {
        let (text, error) = tool(&core, caller(ToolRole::Worker), name, arguments).await;
        assert!(error && text.contains(refusal), "{name}: {text}");
    }
}
