//! The agent's actions past a click, as CDP commands.

use ovra_core::services::{Browser, PageAction, Viewport};

use super::setup;

#[tokio::test]
async fn hover_tap_scroll_drag_select_point_and_emulate_become_cdp_commands() {
    let s = setup();
    let page = s
        .open("s1", "http://localhost:5173/")
        .await
        .expect("open")
        .id;
    s.browser
        .snapshot(&page, None, None)
        .await
        .expect("snapshot");
    s.sent(&[]);
    let phone = Viewport::named("phone").expect("phone");
    for action in [
        PageAction::Hover {
            target: "e5".into(),
        },
        PageAction::Tap {
            target: "e5".into(),
        },
        PageAction::Scroll {
            target: None,
            dx: 0,
            dy: 300,
        },
        PageAction::Drag {
            from: "e5".into(),
            to: "e4".into(),
        },
        PageAction::Select {
            target: "e4".into(),
            values: vec!["Kyiv".into()],
        },
        PageAction::Point {
            target: Some("e5".into()),
            note: "Here".into(),
        },
        PageAction::Point {
            target: None,
            note: String::new(),
        },
        PageAction::Emulate(phone),
    ] {
        let shown = format!("{action:?}");
        s.browser.act(&page, action).await.expect(&shown);
    }
    let sent: Vec<String> = s
        .sent(&[
            "Input.",
            "Emulation.",
            "Runtime.callFunctionOn",
            "Runtime.evaluate",
        ])
        .into_iter()
        // The functions are long; their start says which one ran.
        .map(|line| match line.find("\"functionDeclaration\":\"") {
            Some(at) => format!("{}…", &line[..(at + 40).min(line.len())]),
            None => line,
        })
        .collect();
    insta::assert_debug_snapshot!(sent);
}

#[tokio::test]
async fn a_script_answers_json_and_one_that_never_ends_is_stopped() {
    let s = setup();
    let page = s
        .open("s1", "http://localhost:5173/")
        .await
        .expect("open")
        .id;
    let answer = s
        .browser
        .eval(&page, "return 1".into())
        .await
        .expect("eval");
    assert_eq!(answer, "\"Loading\"");
    let ran = s.sent(&["Runtime.evaluate"]);
    assert!(
        ran.iter()
            .any(|l| l.contains("(async () => {\\nreturn 1\\n})()")),
        "{ran:?}"
    );
    s.sent(&[]);
    let stuck = s.browser.eval(&page, "hang()".into());
    tokio::time::pause();
    let stuck = stuck.await.err().map(|e| e.message);
    assert!(stuck.is_some_and(|m| m.contains("did not answer")));
    // The busy script is ended, not left running in the page.
    s.until("Runtime.terminateExecution").await;
}

#[tokio::test]
async fn locate_says_where_a_ref_is_and_its_name_scrolling_only_when_asked() {
    let s = setup();
    let page = s
        .open("s1", "http://localhost:5173/")
        .await
        .expect("open")
        .id;
    s.browser
        .snapshot(&page, None, None)
        .await
        .expect("snapshot");
    s.sent(&[]);
    let here = s.browser.locate(&page, "e6", false).await.expect("locate");
    assert_eq!((here.x, here.y, here.name.as_str()), (50, 32, "Help"));
    assert_eq!(s.sent(&["DOM."]).len(), 1, "only the box, no scroll");
    s.browser.locate(&page, "e6", true).await.expect("locate");
    let sent = s.sent(&["DOM."]);
    assert!(
        sent[0].starts_with("DOM.scrollIntoViewIfNeeded"),
        "{sent:?}"
    );
    assert!(s.browser.locate(&page, "e99", true).await.is_err());
}
