use crate::fakes::wait;
use serde_json::json;

use super::{fx, next, ok, open, pick, ready_web};
use crate::fakes::FAKE_PNG;
use crate::protocol::ErrorCode;
use crate::protocol::agents::SessionId;
use crate::protocol::browser::PageId;
use crate::protocol::projects::ProjectId;
use crate::services::{ElementRef, PageAction, ToolCaller, ToolRole};

fn caller(session: &str) -> ToolCaller {
    ToolCaller {
        session: SessionId(session.into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Worker,
    }
}

#[tokio::test]
async fn the_tools_reach_the_callers_own_pages_only() {
    let f = fx(true).await;
    ready_web(&f).await;
    let me = caller("s1");
    let page = f
        .core
        .browser_open(&me, "http://localhost:5173/".into(), Some((800, 600)))
        .await
        .unwrap_or_else(|e| panic!("{e}"))
        .id;
    let away = PageAction::Navigate {
        url: "http://127.0.0.1:5173/b".into(),
    };
    let after = f.core.browser_act(&me, &page, away).await;
    assert_eq!(
        after.map(|p| p.url).ok().as_deref(),
        Some("http://127.0.0.1:5173/b")
    );

    let other = caller("s9");
    let refused = [
        f.core.browser_console(&other, &page, 0, 10).err(),
        f.core
            .browser_snapshot(&other, &page, None, None, None)
            .await
            .err(),
        f.core.browser_close(&other, &page).await.err(),
    ];
    for error in refused {
        assert_eq!(error.map(|e| e.code), Some(ErrorCode::NotFound));
    }
    assert!(f.core.browser_close(&me, &page).await.is_ok());
    let gone = f.core.browser_screenshot(&me, &page, None, false).await;
    assert_eq!(gone.err().map(|e| e.code), Some(ErrorCode::NotFound));
}

#[tokio::test]
async fn a_sent_pick_is_inspected_live_or_as_the_person_sent_it() {
    let f = fx(true).await;
    ready_web(&f).await;
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    *super::super::lock(&f.browser.element) = serde_json::from_value(pick("live", "")).ok();
    let attach = json!({"method": "browser.attach", "params": {"page": page, "picks": [pick("sent", "bigger")]}});
    ok(&f.core, attach).await;
    let send = json!({"method": "agents.send", "params": {"session": "s1", "text": "this"}});
    ok(&f.core, send).await;

    let me = caller("s1");
    let pk7 = || ElementRef::Pick("pk7".into());
    let live = f.core.browser_inspect(&me, None, pk7()).await;
    let live = live.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        (live.element.text.as_str(), live.element.note.as_str()),
        ("live", "bigger")
    );
    assert_eq!(live.png, FAKE_PNG);

    ok(
        &f.core,
        json!({"method": "browser.close", "params": {"page": page}}),
    )
    .await;
    let sent = f.core.browser_inspect(&me, None, pk7()).await;
    let sent = sent.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((sent.element.text.as_str(), sent.png.len()), ("sent", 0));
    let unknown = f
        .core
        .browser_inspect(&me, None, ElementRef::Pick("pk1".into()))
        .await;
    assert_eq!(unknown.err().map(|e| e.code), Some(ErrorCode::BadRequest));
    let other = f
        .core
        .browser_inspect(&caller("s9"), Some(PageId("pg1".into())), pk7())
        .await;
    assert_eq!(other.err().map(|e| e.code), Some(ErrorCode::NotFound));
}

#[tokio::test]
async fn the_agents_screenshots_stay_for_the_person_after_its_browser_ends() {
    let f = fx(true).await;
    ready_web(&f).await;
    let me = caller("s1");
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    let shot = f.core.browser_screenshot(&me, &page, None, true).await;
    assert_eq!(shot.ok(), Some((FAKE_PNG.to_vec(), Some(1))));
    ok(
        &f.core,
        json!({"method": "browser.close", "params": {"page": page}}),
    )
    .await;

    let listed = ok(
        &f.core,
        json!({"method": "browser.shots", "params": {"session": "s1"}}),
    )
    .await;
    let listed = serde_json::to_value(listed).unwrap_or_default();
    assert_eq!(listed["data"][0]["url"], "http://localhost:5173/");
    let id = listed["data"][0]["id"].clone();
    let png = ok(
        &f.core,
        json!({"method": "browser.shot", "params": {"session": "s1", "id": id}}),
    )
    .await;
    let png = serde_json::to_value(png).unwrap_or_default();
    assert_eq!(png["data"]["png"], "ZmFrZSBwbmc=");

    let none = ok(
        &f.core,
        json!({"method": "browser.shots", "params": {"session": "s9"}}),
    )
    .await;
    assert_eq!(
        serde_json::to_value(none).unwrap_or_default()["data"],
        json!([])
    );
    let theirs = super::call(
        &f.core,
        json!({"method": "browser.shot", "params": {"session": "s9", "id": id}}),
    )
    .await;
    assert_eq!(theirs.err().map(|e| e.code), Some(ErrorCode::NotFound));
}

#[tokio::test]
async fn a_recording_keeps_frames_for_the_person_and_its_screencast_ends_with_it() {
    let f = fx(true).await;
    ready_web(&f).await;
    let me = caller("s1");
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    assert_eq!(f.core.browser_record(&me, &page, true).ok(), Some(None));
    let again = f.core.browser_record(&me, &page, true);
    assert_eq!(again.err().map(|e| e.code), Some(ErrorCode::Conflict));
    let theirs = f.core.browser_record(&caller("s2"), &page, false);
    assert_eq!(theirs.err().map(|e| e.code), Some(ErrorCode::NotFound));
    assert!(f.browser.frame(&page, "/9j/"));
    // The person stops watching: the recording still gets its frames.
    ok(
        &f.core,
        json!({"method": "browser.screencast", "params": {"page": page, "on": false}}),
    )
    .await;
    assert_eq!(f.browser.page(&page).map(|p| p.screencast), Some(true));
    let done = f.core.browser_record(&me, &page, false);
    let done = done
        .ok()
        .flatten()
        .unwrap_or_else(|| panic!("no recording"));
    assert_eq!(done.frames, 1);
    assert_eq!(f.browser.page(&page).map(|p| p.screencast), Some(false));

    let listed = ok(
        &f.core,
        json!({"method": "browser.recordings", "params": {"session": "s1"}}),
    )
    .await;
    let listed = serde_json::to_value(listed).unwrap_or_default();
    assert_eq!(listed["data"][0]["frames"], 1);
    let frames = ok(
        &f.core,
        json!({"method": "browser.recording", "params": {"session": "s1", "id": done.id}}),
    )
    .await;
    let frames = serde_json::to_value(frames).unwrap_or_default();
    assert_eq!(frames["data"]["frames"][0]["jpeg"], "/9j/");
    let other = super::call(
        &f.core,
        json!({"method": "browser.recording", "params": {"session": "s9", "id": done.id}}),
    )
    .await;
    assert_eq!(other.err().map(|e| e.code), Some(ErrorCode::NotFound));
}

#[tokio::test]
async fn a_recording_ends_as_its_page_or_session_does_and_keeps_the_persons_view() {
    let f = fx(true).await;
    ready_web(&f).await;
    let me = caller("s1");
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    let watch = json!({"method": "browser.screencast", "params": {"page": page, "on": true}});
    ok(&f.core, watch).await;
    assert!(f.core.browser_record(&me, &page, true).is_ok());
    assert!(f.core.browser_record(&me, &page, false).is_ok());
    // The person still watches it.
    assert_eq!(f.browser.page(&page).map(|p| p.screencast), Some(true));

    assert!(f.core.browser_record(&me, &page, true).is_ok());
    assert!(f.browser.frame(&page, "/9j/"));
    assert!(f.core.browser_close(&me, &page).await.is_ok());
    let second = open(&f.core, "http://localhost:5173/").await;
    let second = second.unwrap_or_else(|e| panic!("{e}")).id;
    assert!(f.core.browser_record(&me, &second, true).is_ok());
    crate::browser::session_ended(&f.core, &SessionId("s1".into()));
    let listed = ok(
        &f.core,
        json!({"method": "browser.recordings", "params": {"session": "s1"}}),
    )
    .await;
    let frames: Vec<u64> = serde_json::to_value(listed).unwrap_or_default()["data"]
        .as_array()
        .map(|all| all.iter().filter_map(|r| r["frames"].as_u64()).collect())
        .unwrap_or_default();
    // The closed page's recording with its frame, then the ended session's.
    assert_eq!(frames, [1, 0]);
}

#[tokio::test]
async fn the_person_reads_the_errors_and_warnings_a_page_logged() {
    let f = fx(true).await;
    ready_web(&f).await;
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    f.browser.with_page(&page, |p| {
        for (n, level) in [(1, "log"), (2, "error"), (3, "warning"), (4, "info")] {
            p.console.push(crate::services::ConsoleEntry {
                n,
                level: level.into(),
                text: format!("line {n}"),
                stack: Vec::new(),
            });
        }
    });
    let read = |since: u64| {
        let page = page.clone();
        let core = &f.core;
        async move {
            let answer = ok(
                core,
                json!({"method": "browser.console", "params": {"page": page, "since": since}}),
            )
            .await;
            serde_json::to_value(answer).unwrap_or_default()["data"]["lines"].clone()
        }
    };
    assert_eq!(
        read(0).await,
        json!([{"n": 2, "level": "error", "text": "line 2"},
            {"n": 3, "level": "warning", "text": "line 3"}])
    );
    assert_eq!(
        read(2).await,
        json!([{"n": 3, "level": "warning", "text": "line 3"}])
    );
    let gone = super::call(
        &f.core,
        json!({"method": "browser.console", "params": {"page": "pg9"}}),
    )
    .await;
    assert_eq!(gone.err().map(|e| e.code), Some(ErrorCode::NotFound));
}

fn script_asked(event: crate::protocol::Event) -> Option<String> {
    match event {
        crate::protocol::Event::Browser(
            crate::protocol::browser::BrowserEvent::NavigationAsked {
                origin,
                script: true,
                ..
            },
        ) => Some(origin),
        _ => None,
    }
}

#[tokio::test]
async fn a_script_asks_the_person_first_only_where_they_typed() {
    let f = fx(true).await;
    ready_web(&f).await;
    let me = caller("s1");
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    // Nobody typed: the script runs at once.
    let ran = f.core.browser_eval(&me, &page, "return 1".into()).await;
    assert_eq!(ran.ok().as_deref(), Some("8"));

    // A click is not typing; a key is.
    for event in [
        json!({"kind": "mouse_down", "x": 1, "y": 1, "button": "left", "clicks": 1, "modifiers": 0}),
        json!({"kind": "key_down", "key": "a", "code": "KeyA", "text": "a", "modifiers": 0}),
    ] {
        let input = json!({"method": "browser.input", "params": {"page": page, "event": event}});
        ok(&f.core, input).await;
    }
    // The origin is typed on, so another page of it asks too.
    let other = open(&f.core, "http://localhost:5173/b").await;
    let other = other.unwrap_or_else(|e| panic!("{e}")).id;
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let (me2, other2) = (me.clone(), other.clone());
    let running =
        tokio::spawn(async move { core.browser_eval(&me2, &other2, "return 22".into()).await });
    let origin = next(&mut rx, script_asked).await;
    assert_eq!(origin, "http://localhost:5173");
    // A navigation answer does not answer a script.
    let wrong = json!({"method": "browser.answer_navigation", "params": {
        "page": other, "origin": origin, "allow": true}});
    assert!(
        f.core
            .handle(serde_json::from_value(wrong).unwrap_or_else(|e| panic!("{e}")))
            .await
            .is_err()
    );
    let deny = json!({"method": "browser.answer_navigation", "params": {
        "page": other, "origin": origin, "allow": false, "script": true}});
    ok(&f.core, deny).await;
    let refused = running.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    // The answer holds for the session: no second ask.
    let again = f.core.browser_eval(&me, &page, "return 1".into()).await;
    assert_eq!(again.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    let scripts = f.browser.page(&page).map(|p| p.scripts);
    assert_eq!(scripts, Some(vec!["return 1".to_owned()]));
    let audit = super::navigations(&f);
    let script = |e: &serde_json::Value| {
        e["script"] == true && e["allowed"] == false && e["origin"] == "http://localhost:5173"
    };
    assert!(audit.iter().any(script), "{audit:?}");
}

#[tokio::test]
async fn a_scripts_call_puts_no_card_for_a_typed_page_or_a_new_origin() {
    let f = fx(true).await;
    ready_web(&f).await;
    let me = caller("s1");
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    let key = json!({"kind": "key_down", "key": "a", "code": "KeyA", "text": "a", "modifiers": 0});
    let input = json!({"method": "browser.input", "params": {"page": page, "event": key}});
    ok(&f.core, input).await;
    let mut rx = f.core.subscribe();
    // Where the person typed, a script's eval is refused, not asked.
    let (ran, waits) = crate::code::as_script_call(
        me.session.clone(),
        f.core.browser_eval(&me, &page, "return 1".into()),
    )
    .await;
    assert_eq!(
        (ran.err().map(|e| e.code), waits),
        (Some(ErrorCode::Forbidden), true)
    );
    // A navigation to an origin nobody answered for is refused before it starts.
    let away = PageAction::Navigate {
        url: "https://example.com/".into(),
    };
    let (moved, waits) =
        crate::code::as_script_call(me.session.clone(), f.core.browser_act(&me, &page, away)).await;
    assert_eq!(
        (moved.err().map(|e| e.code), waits),
        (Some(ErrorCode::Forbidden), true)
    );
    while let Ok(event) = rx.try_recv() {
        assert!(
            !matches!(
                event,
                crate::protocol::Event::Browser(
                    crate::protocol::browser::BrowserEvent::NavigationAsked { .. }
                )
            ),
            "{event:?}"
        );
    }
    let scripts = f.browser.page(&page).map(|p| p.scripts);
    assert_eq!(scripts, Some(Vec::new()));
}

#[tokio::test]
async fn once_allowed_scripts_run_where_the_person_typed_without_asking_again() {
    let f = fx(true).await;
    ready_web(&f).await;
    let me = caller("s1");
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    let key = json!({"kind": "key_down", "key": "a", "code": "KeyA", "text": "a", "modifiers": 0});
    ok(
        &f.core,
        json!({"method": "browser.input", "params": {"page": page, "event": key}}),
    )
    .await;
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let (me2, page2) = (me.clone(), page.clone());
    let running =
        tokio::spawn(async move { core.browser_eval(&me2, &page2, "return 22".into()).await });
    let origin = next(&mut rx, script_asked).await;
    let allow = json!({"method": "browser.answer_navigation", "params": {
        "page": page, "origin": origin, "allow": true, "script": true}});
    ok(&f.core, allow).await;
    let ran = running.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(ran.ok().as_deref(), Some("9"));
    let again = f.core.browser_eval(&me, &page, "return 1".into()).await;
    assert_eq!(again.ok().as_deref(), Some("8"));
}

#[tokio::test]
async fn what_a_script_read_while_the_person_typed_is_dropped() {
    let f = fx(true).await;
    ready_web(&f).await;
    let me = caller("s1");
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    let hold = std::sync::Arc::new(tokio::sync::Notify::new());
    *super::super::lock(&f.browser.eval_waits) = Some(hold.clone());
    let core = f.core.clone();
    let (me2, page2) = (me.clone(), page.clone());
    let running = tokio::spawn(async move {
        core.browser_eval(&me2, &page2, "return input.value".into())
            .await
    });
    // The script runs; the person types meanwhile.
    wait::until("the page's script", || {
        !f.browser.page(&page).is_none_or(|p| p.scripts.is_empty())
    })
    .await;
    let key = json!({"kind": "key_down", "key": "a", "code": "KeyA", "text": "a", "modifiers": 0});
    ok(
        &f.core,
        json!({"method": "browser.input", "params": {"page": page, "event": key}}),
    )
    .await;
    hold.notify_one();
    let dropped = running.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(dropped.err().map(|e| e.code), Some(ErrorCode::Forbidden));
}

#[tokio::test]
async fn routes_ask_where_the_person_typed_and_end_without_asking() {
    let f = fx(true).await;
    ready_web(&f).await;
    let me = caller("s1");
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    let empty = crate::services::Route {
        url: "*/api/*".into(),
        status: 200,
        content_type: "application/json".into(),
        body: "[]".into(),
    };
    let set = f.core.browser_route(&me, &page, vec![empty.clone()]).await;
    assert!(set.is_ok(), "{set:?}");
    assert_eq!(f.browser.page(&page).map(|p| p.routes.len()), Some(1));
    let key = json!({"kind": "key_down", "key": "a", "code": "KeyA", "text": "a", "modifiers": 0});
    ok(
        &f.core,
        json!({"method": "browser.input", "params": {"page": page, "event": key}}),
    )
    .await;
    // Typing ends routes nobody asked the person about.
    assert_eq!(f.browser.page(&page).map(|p| p.routes.len()), Some(0));
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let (me2, page2) = (me.clone(), page.clone());
    let running = tokio::spawn(async move { core.browser_route(&me2, &page2, vec![empty]).await });
    let origin = next(&mut rx, script_asked).await;
    let deny = json!({"method": "browser.answer_navigation", "params": {
        "page": page, "origin": origin, "allow": false, "script": true}});
    ok(&f.core, deny).await;
    let refused = running.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    // Ending the routes only takes reach away: no ask.
    let ended = f.core.browser_route(&me, &page, Vec::new()).await;
    assert!(ended.is_ok(), "{ended:?}");
    assert_eq!(f.browser.page(&page).map(|p| p.routes.len()), Some(0));
}

#[tokio::test]
async fn routes_set_while_the_person_types_go_again() {
    let f = fx(true).await;
    ready_web(&f).await;
    let me = caller("s1");
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    let other = open(&f.core, "http://localhost:5173/b").await;
    let other = other.unwrap_or_else(|e| panic!("{e}")).id;
    let route = crate::services::Route {
        url: "*".into(),
        status: 200,
        content_type: "text/plain".into(),
        body: String::new(),
    };
    let set = f.core.browser_route(&me, &other, vec![route.clone()]).await;
    assert!(set.is_ok(), "{set:?}");
    let waits = std::sync::Arc::new(tokio::sync::Notify::new());
    if let Ok(mut w) = f.browser.route_waits.lock() {
        *w = Some(waits.clone());
    }
    let core = f.core.clone();
    let (me2, page2) = (me.clone(), page.clone());
    let running = tokio::spawn(async move { core.browser_route(&me2, &page2, vec![route]).await });
    wait::until("the route set", || {
        f.browser.page(&page).map(|p| p.routes.len()) == Some(1)
    })
    .await;
    // The person types while the routes are being set; the unroute of
    // every page of the origin waits for the fake too.
    let key = json!({"kind": "key_down", "key": "a", "code": "KeyA", "text": "a", "modifiers": 0});
    let core = f.core.clone();
    let input = json!({"method": "browser.input", "params": {"page": page, "event": key}});
    let typing = tokio::spawn(async move { ok(&core, input).await });
    waits.notify_waiters();
    wait::until("the typing and the routes set", || {
        waits.notify_waiters();
        typing.is_finished() && running.is_finished()
    })
    .await;
    typing.await.unwrap_or_else(|e| panic!("{e}"));
    let refused = running.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    for p in [&page, &other] {
        assert_eq!(f.browser.page(p).map(|p| p.routes.len()), Some(0));
    }
    // The key reached the page.
    assert_eq!(f.browser.page(&page).map(|p| p.inputs.len()), Some(1));
}

#[tokio::test]
async fn a_picture_the_agent_made_is_kept_for_the_person_like_its_screenshots() {
    let f = fx(true).await;
    let me = caller("s1");
    let root = std::path::Path::new(super::ROOT);
    let png = b"\x89PNG\r\n\x1a\nrest";
    f.fs.put_bytes(root, "shots/calendar.png", png);
    f.fs.put_bytes(root, "shots/key.bin", b"\x00secret");
    f.fs.put(root, ".env", "TOKEN=1");
    let id = f
        .core
        .show_image(&me, "shots/calendar.png", "Calendar opens")
        .await;
    let id = id.unwrap_or_else(|e| panic!("{e}"));
    // Kept by the simulator's screenshots too, under their own title.
    let sim = f.core.keep_screenshot(&me, "Simulator screen", png);
    assert_eq!(sim, Some(id + 1));
    let listed = ok(
        &f.core,
        json!({"method": "browser.shots", "params": {"session": "s1"}}),
    )
    .await;
    let listed = serde_json::to_value(listed).unwrap_or_default();
    assert_eq!(listed["data"][0]["title"], "Calendar opens");
    assert_eq!(listed["data"][0]["url"], "");
    assert_eq!(listed["data"][1]["title"], "Simulator screen");
    f.fs.put_bytes(root, "shots/photo.jpg", &[0xFF, 0xD8, 0xFF, 0xE0]);
    // Only a PNG of its own work dir, with a one-line caption.
    for (path, caption) in [
        ("shots/photo.jpg", "x"),
        ("shots/key.bin", "x"),
        (".env", "x"),
        ("shots/none.png", "x"),
        ("../a/shots/calendar.png", "x"),
        ("shots/calendar.png", ""),
        ("shots/calendar.png", "two\nlines"),
    ] {
        let refused = f.core.show_image(&me, path, caption).await;
        assert!(refused.is_err(), "{path} {caption:?}");
    }
}

#[tokio::test]
async fn a_pages_console_is_a_source_of_the_tasks_log_until_it_closes() {
    use crate::protocol::logs::{LogLevel, LogQuery};
    let f = fx(true).await;
    ready_web(&f).await;
    let me = caller("s1");
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    let console = |n: u64, level: &str| crate::services::ConsoleEntry {
        n,
        level: level.into(),
        text: format!("line {n}"),
        stack: Vec::new(),
    };
    f.browser.with_page(&page, |p| {
        p.console.extend([console(1, "log"), console(2, "error")]);
    });
    let read = |since: u64| {
        let query = LogQuery {
            since: Some(since),
            ..LogQuery::default()
        };
        f.core
            .logs_page(&me.project, Some(&me.session), &query)
            .unwrap_or_else(|e| panic!("{e}"))
    };
    let id = format!("browser:{}", page.0);
    let first = read(0);
    assert!(first.sources.iter().any(|s| s.id == id));
    let levels: Vec<LogLevel> = first
        .entries
        .iter()
        .filter(|e| e.source == id)
        .map(|e| e.level)
        .collect();
    assert_eq!(levels, [LogLevel::Info, LogLevel::Error]);
    // Read once: a later read brings only what came after.
    f.browser
        .with_page(&page, |p| p.console.push(console(3, "warning")));
    let texts: Vec<String> = read(first.next)
        .entries
        .into_iter()
        .map(|e| e.text)
        .collect();
    assert_eq!(texts, ["line 3"]);
    assert!(f.core.browser_close(&me, &page).await.is_ok());
    assert!(read(0).sources.iter().any(|s| s.id == id && s.ended));
}

#[tokio::test]
async fn the_person_watching_sees_what_the_agent_does_and_where() {
    let f = fx(true).await;
    ready_web(&f).await;
    let me = caller("s1");
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    f.browser.with_page(&page, |p| {
        let button = crate::services::Located {
            x: 40,
            y: 12,
            name: "Sign in".into(),
        };
        p.located.insert("e3".into(), button);
    });
    let mut rx = f.core.subscribe();
    let acting = |e: crate::protocol::Event| match e {
        crate::protocol::Event::Browser(crate::protocol::browser::BrowserEvent::Acting {
            caption,
            at,
            ..
        }) => Some((caption, at.map(|s| (s.x, s.y)))),
        _ => None,
    };
    let click = || PageAction::Click {
        target: "e3".into(),
        button: crate::protocol::browser::MouseButton::Left,
        double: false,
        modifiers: 0,
    };

    // Nobody watches: the caption alone, without asking where.
    assert!(f.core.browser_act(&me, &page, click()).await.is_ok());
    assert_eq!(next(&mut rx, acting).await, ("Clicks".into(), None));

    let watch = json!({"method": "browser.screencast", "params": {"page": page, "on": true}});
    ok(&f.core, watch).await;
    assert!(f.core.browser_act(&me, &page, click()).await.is_ok());
    assert_eq!(
        next(&mut rx, acting).await,
        ("Clicks Sign in".into(), Some((40, 12)))
    );

    // An element it cannot find: the caption alone, and the step still runs.
    let gone = PageAction::Hover {
        target: "e9".into(),
    };
    assert!(f.core.browser_act(&me, &page, gone.clone()).await.is_ok());
    assert_eq!(next(&mut rx, acting).await, ("Points".into(), None));
    assert_eq!(
        f.browser
            .page(&page)
            .and_then(|p| p.actions.last().cloned()),
        Some(gone)
    );

    // Typing is located without scrolling; a click may scroll first.
    let typed = PageAction::Type {
        target: "e3".into(),
        text: "x".into(),
        submit: false,
    };
    assert!(f.core.browser_act(&me, &page, typed).await.is_ok());
    let locates = f.browser.page(&page).map(|p| p.locates).unwrap_or_default();
    let flags: Vec<bool> = locates.iter().map(|(_, scroll)| *scroll).collect();
    assert_eq!(flags, [true, true, false]);
}

#[tokio::test]
async fn the_component_tree_is_a_fixed_script_guarded_as_one() {
    let f = fx(true).await;
    ready_web(&f).await;
    let me = caller("s1");
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    let tree = f
        .core
        .browser_components(&me, &page, Some("Cart\""), 5)
        .await;
    assert!(tree.is_ok(), "{tree:?}");
    let scripts = f.browser.page(&page).map(|p| p.scripts).unwrap_or_default();
    let script = scripts.last().map(String::as_str).unwrap_or_default();
    assert!(script.starts_with("// The page's component tree"));
    assert!(
        script.ends_with("\nreturn components(\"Cart\\\"\", 5);"),
        "{script}"
    );
    // Typed on: it asks as a script does.
    let key = json!({"kind": "key_down", "key": "a", "code": "KeyA", "text": "a", "modifiers": 0});
    ok(
        &f.core,
        json!({"method": "browser.input", "params": {"page": page, "event": key}}),
    )
    .await;
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let (me2, page2) = (me.clone(), page.clone());
    let running =
        tokio::spawn(async move { core.browser_components(&me2, &page2, None, 30).await });
    assert_eq!(next(&mut rx, script_asked).await, "http://localhost:5173");
    let deny = json!({"method": "browser.answer_navigation", "params": {
        "page": page, "origin": "http://localhost:5173", "allow": false, "script": true}});
    ok(&f.core, deny).await;
    let refused = running.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Forbidden));
}

#[tokio::test]
async fn a_component_list_that_does_not_parse_is_an_error() {
    let f = fx(true).await;
    ready_web(&f).await;
    let me = caller("s1");
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    let read = f
        .core
        .browser_components(&me, &page, Some("unreadable"), 5)
        .await;
    assert_eq!(read.err().map(|e| e.code), Some(ErrorCode::Internal));
}

#[tokio::test]
async fn a_pages_requests_join_the_tasks_network_once_they_end() {
    let f = fx(true).await;
    ready_web(&f).await;
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    let entry = |n: u64, status: Option<u16>| crate::services::NetworkEntry {
        n,
        method: "GET".into(),
        url: format!("http://localhost:5173/api/{n}"),
        status,
        error: None,
    };
    f.browser.with_page(&page, |p| {
        p.network
            .extend([entry(1, Some(200)), entry(2, None), entry(3, Some(404))]);
    });
    let project = ProjectId("p1".into());
    let s1 = SessionId("s1".into());
    let paths = |core: &crate::Core| {
        let page = core.net_page(&project, Some(&s1), Some(0));
        let page = page.unwrap_or_else(|e| panic!("{e}"));
        page.requests
            .into_iter()
            .map(|r| (r.path.unwrap_or_default(), r.status))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        paths(&f.core),
        [("/api/1".into(), Some(200)), ("/api/3".into(), Some(404))]
    );
    // The running one is taken once it ends, and none twice.
    f.browser
        .with_page(&page, |p| p.network[1].status = Some(201));
    assert_eq!(paths(&f.core).len(), 3);
    assert_eq!(paths(&f.core)[2], ("/api/2".into(), Some(201)));
}

#[tokio::test]
async fn a_request_that_never_ends_holds_up_no_other_and_a_closed_page_keeps_its_rows() {
    let f = fx(true).await;
    ready_web(&f).await;
    let me = caller("s1");
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    let entry = |n: u64, status: Option<u16>| crate::services::NetworkEntry {
        n,
        method: "GET".into(),
        url: format!("http://localhost:5173/{n}"),
        status,
        error: None,
    };
    let project = ProjectId("p1".into());
    let s1 = SessionId("s1".into());
    let count = |core: &crate::Core| {
        let page = core.net_page(&project, Some(&s1), Some(0));
        page.unwrap_or_else(|e| panic!("{e}")).requests.len()
    };
    // A stream that stays open, then many more.
    f.browser
        .with_page(&page, |p| p.network.push(entry(1, None)));
    assert_eq!(count(&f.core), 0);
    f.browser.with_page(&page, |p| {
        p.network
            .extend((2..=700).map(|n| entry(n, (n != 600).then_some(200))));
    });
    assert_eq!(count(&f.core), 698);
    // Running ones are read again past one batch, and taken once they end.
    f.browser.with_page(&page, |p| {
        for e in &mut p.network {
            if e.n == 1 || e.n == 600 {
                e.status = Some(200);
            }
        }
    });
    assert_eq!(count(&f.core), 700);
    // Ones that end after the last read are still taken once the page closes.
    f.browser
        .with_page(&page, |p| p.network.push(entry(701, Some(200))));
    assert!(f.core.browser_close(&me, &page).await.is_ok());
    assert_eq!(count(&f.core), 701);
}

#[tokio::test]
async fn an_ended_sessions_pages_give_their_last_requests_before_its_browser_ends() {
    let f = fx(true).await;
    ready_web(&f).await;
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    f.browser.with_page(&page, |p| {
        p.network.push(crate::services::NetworkEntry {
            n: 1,
            method: "GET".into(),
            url: "http://localhost:5173/last".into(),
            status: Some(200),
            error: None,
        });
    });
    let s1 = SessionId("s1".into());
    f.core.net().session_ended(&f.core, &s1);
    crate::browser::session_ended(&f.core, &s1);
    let listed = f.core.net_page(&ProjectId("p1".into()), Some(&s1), Some(0));
    let paths: Vec<_> = listed
        .unwrap_or_else(|e| panic!("{e}"))
        .requests
        .into_iter()
        .filter_map(|r| r.path)
        .collect();
    assert_eq!(paths, ["/last"]);
}

#[tokio::test]
async fn a_control_that_deletes_is_clicked_only_under_its_own_name() {
    let f = fx(true).await;
    ready_web(&f).await;
    let me = caller("s1");
    let page = open(&f.core, "http://localhost:5173/").await;
    let page = page.unwrap_or_else(|e| panic!("{e}")).id;
    let named = |name: &str| crate::services::Located {
        x: 1,
        y: 2,
        name: name.into(),
    };
    f.browser.with_page(&page, |p| {
        p.located.insert("e3".into(), named("Delete all drafts"));
        p.located.insert("e4".into(), named("Send"));
    });
    let click = |target: &str| PageAction::Click {
        target: target.into(),
        button: crate::protocol::browser::MouseButton::Left,
        double: false,
        modifiers: 0,
    };
    let done = || {
        f.browser
            .page(&page)
            .map(|p| p.actions.len())
            .unwrap_or_default()
    };
    let before = done();
    for expect in [None, Some("Delete")] {
        let refused = f.core.browser_press(&me, &page, click("e3"), expect).await;
        assert_eq!(refused.map_err(|e| e.code).err(), Some(ErrorCode::Conflict));
    }
    let tap = PageAction::Tap {
        target: "e3".into(),
    };
    let refused = f.core.browser_press(&me, &page, tap.clone(), None).await;
    assert_eq!(refused.map_err(|e| e.code).err(), Some(ErrorCode::Conflict));
    assert_eq!(done(), before);
    for (action, expect) in [
        (click("e3"), Some("Delete all drafts")),
        (tap, Some("delete ALL drafts")),
        (click("e4"), None),
    ] {
        assert!(
            f.core
                .browser_press(&me, &page, action, expect)
                .await
                .is_ok()
        );
    }
    assert_eq!(done(), before + 3);
}
