use std::sync::Arc;

use ovra_core::Core;
use ovra_core::protocol::Event;
use ovra_core::protocol::ext::ExtEvent;
use ovra_fs_index::FsIndex;
use ovra_store::Store;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};
use tokio::sync::mpsc;

use super::CoreLink;
use crate::core_calls::{Call, Calls, Here};

/// A link to a core in this process, the core and the link's events.
async fn linked(data: &std::path::Path) -> (CoreLink, Core, mpsc::Receiver<String>) {
    let store = Arc::new(Store::open(data).unwrap_or_else(|e| panic!("{e}")));
    let fs = Arc::new(FsIndex::new());
    let core = Core::builder("test").projects(store.clone()).build();
    let (events_tx, events) = mpsc::channel(super::EVENTS_HELD);
    let calls = Calls::new(core.clone(), fs, store);
    let link = CoreLink::in_process(core.clone(), calls, crate::core_main::hello(), events_tx)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    (link, core, events)
}

#[tokio::test]
async fn told_calls_reach_the_core_in_order() {
    let data = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (link, core, _events) = linked(data.path()).await;
    let mut heard = core.subscribe();
    // Each call changes what the one before set, so the core says so
    // each time; two swapped calls would set one value twice.
    for n in 0..20 {
        let here = if n % 2 == 0 { Here::Off } else { Here::On };
        link.tell(Call::SetScreens { here });
    }
    link.drained().await;
    let mut changes = 0;
    while let Ok(event) = heard.try_recv() {
        if matches!(event, Event::Ext(ExtEvent::Changed)) {
            changes += 1;
        }
    }
    assert_eq!(changes, 20);
}

#[tokio::test]
async fn a_page_frame_is_answered_under_its_own_id_and_events_follow() {
    let data = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (link, _core, mut events) = linked(data.path()).await;
    assert_eq!(
        events.recv().await.as_deref(),
        Some(r#"{"event":{"type":"info.ready"}}"#)
    );
    // Two pages' worth of the same id: each gets its own answer.
    let frame = r#"{"id":7,"method":"projects.list"}"#;
    let (a, b) = tokio::join!(link.call(frame), link.call(frame));
    for reply in [a, b] {
        assert!(reply.starts_with(r#"{"id":7,"result""#), "{reply}");
    }
    assert_eq!(link.ask(Call::QuitWarning {}).await, Ok(None::<String>));
}

#[tokio::test]
async fn a_page_cannot_write_a_line_of_its_own() {
    let data = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
    let (link, _core, _events) = linked(data.path()).await;
    for frame in [
        r#"{"app":{"id":1,"call":{"quit_warning":{}}}}"#,
        r#"{"quit":{}}"#,
        r#"{"ping":{}}"#,
        r#"{"id":3,"method":"projects.list","app":{}}"#,
        r#"{"id":4,"method":"projects.list","quit":{}}"#,
        r#"{"id":-1,"method":"projects.list"}"#,
        "not json",
    ] {
        let reply = link.call(frame).await;
        assert!(
            reply.contains(r#""code":"bad_request""#),
            "{frame}: {reply}"
        );
    }
}

#[tokio::test]
async fn once_the_core_is_gone_every_call_hears_so() {
    let (link, mut lines, core_write, _events) = fake_core(4).await;
    // The core reads one frame, then ends.
    let core = tokio::spawn(async move {
        let _ = lines.next_line().await;
        drop(core_write);
    });
    let reply = link.call(r#"{"id":5,"method":"projects.list"}"#).await;
    assert!(reply.contains(r#""code":"unavailable""#), "{reply}");
    let _ = core.await;
    let again = link.ask::<serde_json::Value>(Call::ScreensGone {}).await;
    assert!(again.is_err());
}

/// A link to a fake core on the other end of a stream: the link, the
/// core's ends and the link's events (`held` of them at most).
async fn fake_core(
    held: usize,
) -> (
    CoreLink,
    tokio::io::Lines<tokio::io::BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>>,
    tokio::io::WriteHalf<tokio::io::DuplexStream>,
    mpsc::Receiver<String>,
) {
    let (window_side, core_side) = tokio::io::duplex(1 << 16);
    let (core_read, mut core_write) = tokio::io::split(core_side);
    let (read, write) = tokio::io::split(window_side);
    let (events_tx, events) = mpsc::channel(held);
    let hello = serde_json::json!({ "hello": crate::core_main::hello() });
    core_write
        .write_all(format!("{hello}\n").as_bytes())
        .await
        .unwrap_or_default();
    let (link, _) = CoreLink::open(tokio::io::BufReader::new(read), write, events_tx, 256)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let lines = tokio::io::BufReader::new(core_read).lines();
    (link, lines, core_write, events)
}

#[tokio::test]
async fn a_window_that_fell_behind_hears_resync() {
    let (link, mut lines, mut core_write, mut events) = fake_core(2).await;
    let ready = r#"{"event":{"type":"info.ready"}}"#;
    let answer = async move {
        let asked = lines.next_line().await.ok().flatten().unwrap_or_default();
        assert!(asked.starts_with(r#"{"id":1,"#), "{asked}");
        // Five events, then the reply: two fit, three are skipped.
        let mut out = format!("{ready}\n").repeat(5);
        out.push_str("{\"id\":1,\"result\":null}\n");
        core_write
            .write_all(out.as_bytes())
            .await
            .unwrap_or_default();
        core_write
    };
    let (reply, mut core_write) =
        tokio::join!(link.call(r#"{"id":9,"method":"projects.list"}"#), answer);
    assert_eq!(reply, r#"{"id":9,"result":null}"#);
    for _ in 0..2 {
        assert_eq!(events.recv().await.as_deref(), Some(ready));
    }
    core_write
        .write_all(format!("{ready}\n").as_bytes())
        .await
        .unwrap_or_default();
    assert_eq!(
        events.recv().await.as_deref(),
        Some(r#"{"event":{"type":"info.resync","data":{"skipped":3}}}"#)
    );
    assert_eq!(events.recv().await.as_deref(), Some(ready));
}

#[tokio::test]
async fn a_request_too_long_for_the_link_is_refused_and_the_link_stays() {
    let (link, mut lines, mut core_write, _events) = fake_core(2).await;
    let long = "x".repeat(256);
    let frame = format!(r#"{{"id":2,"method":"info.receive_import","params":"{long}"}}"#);
    let reply: serde_json::Value =
        serde_json::from_str(&link.call(&frame).await).unwrap_or_default();
    assert_eq!(reply["id"], 2);
    assert_eq!(reply["error"]["code"], "bad_request");
    // Nothing went on the link; the next request does.
    let core = tokio::spawn(async move {
        let asked = lines.next_line().await.ok().flatten().unwrap_or_default();
        assert!(asked.starts_with(r#"{"id":"#), "{asked}");
        core_write
            .write_all(b"{\"id\":2,\"result\":null}\n")
            .await
            .unwrap_or_default();
    });
    let reply = link.call(r#"{"id":3,"method":"projects.list"}"#).await;
    assert_eq!(reply, r#"{"id":3,"result":null}"#);
    let _ = core.await;
}

#[tokio::test]
async fn quit_asks_the_core_to_end_and_waits_until_it_did() {
    let (link, mut lines, core_write, _events) = fake_core(2).await;
    let core = tokio::spawn(async move {
        let line = lines.next_line().await.ok().flatten();
        // The core ends: its side of the link closes.
        drop(core_write);
        line
    });
    link.quit().await;
    let asked = core.await.ok().flatten();
    assert_eq!(asked.as_deref(), Some(ovra_transport::stdio::QUIT));
    let after = link.ask::<serde_json::Value>(Call::ScreensGone {}).await;
    assert!(after.is_err());
}

#[tokio::test]
async fn a_link_says_when_its_core_is_gone() {
    let (link, lines, core_write, _events) = fake_core(2).await;
    assert!(!link.gone());
    drop((lines, core_write));
    link.ended().await;
    assert!(link.gone());
}

#[tokio::test]
async fn a_quit_while_the_core_starts_again_reaches_the_new_core() {
    let (link, _old_lines, _old_write, _events) = fake_core(2).await;
    // The core is being started again (`apart::keep` holds this).
    let restarting = link.restarting.lock().await;
    let quitting = tokio::spawn({
        let link = link.clone();
        async move { link.quit().await }
    });
    let (window_side, core_side) = tokio::io::duplex(1 << 12);
    let (core_read, mut core_write) = tokio::io::split(core_side);
    let (read, write) = tokio::io::split(window_side);
    let hello = serde_json::json!({ "hello": crate::core_main::hello() });
    core_write
        .write_all(format!("{hello}\n").as_bytes())
        .await
        .unwrap_or_default();
    let (events_tx, _new_events) = mpsc::channel(2);
    let (shared, _) = super::connect(tokio::io::BufReader::new(read), write, events_tx, 256)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    link.replace(shared);
    drop(restarting);
    let mut lines = tokio::io::BufReader::new(core_read).lines();
    let asked = lines.next_line().await.ok().flatten();
    assert_eq!(asked.as_deref(), Some(ovra_transport::stdio::QUIT));
    drop((lines, core_write));
    let _ = quitting.await;
}
