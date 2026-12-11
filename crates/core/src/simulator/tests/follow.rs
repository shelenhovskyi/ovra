//! A simulator in use writes into the task's log.

use crate::fakes::wait;
use serde_json::json;

use super::{agent, call, fixture, iphone};
use crate::Core;
use crate::fakes::FakeSimulators;
use crate::protocol::Response;
use crate::protocol::logs::{LogEntry, LogLevel, LogsPage, LogsResponse};
use crate::protocol::simulator::{SimCrash, SimLogLine};
use crate::services::ToolCaller;

fn line(level: &str, message: &str) -> SimLogLine {
    SimLogLine {
        time: "18:00:00.000".into(),
        level: level.into(),
        process: "Demo".into(),
        message: message.into(),
    }
}

async fn read(core: &Core, session: Option<&ToolCaller>) -> LogsPage {
    let mut params = json!({"project": "p1"});
    if let Some(me) = session {
        params["session"] = json!(me.session.0);
    }
    match call(core, json!({"method": "logs.read", "params": params})).await {
        Ok(Response::Logs(LogsResponse::Page(page))) => page,
        other => panic!("{other:?}"),
    }
}

/// Lets the stream's task run until `done` holds, a bounded number of
/// turns.
async fn until(
    core: &Core,
    me: Option<&ToolCaller>,
    done: impl Fn(&[LogEntry]) -> bool,
) -> LogsPage {
    wait::until_some_async("the log lines", async || {
        let page = read(core, me).await;
        done(&page.entries).then_some(page)
    })
    .await
}

/// Waits until the core follows the simulator's log.
async fn following(sims: &FakeSimulators) {
    wait::until("the log followed", || {
        !sims
            .follows
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
    })
    .await;
}

fn sender(sims: &FakeSimulators) -> tokio::sync::mpsc::Sender<SimLogLine> {
    let follows = sims.follows.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(follows.len(), 1, "one stream a device");
    follows[0].1.clone()
}

#[tokio::test]
async fn a_workers_simulator_writes_its_lines_and_crashes_into_its_log() {
    let (core, _, sims) = fixture(&["App.xcodeproj/x"], FakeSimulators::mac()).await;
    let me = agent(&core, false).await;
    core.simulator_boot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    // Its own calls after the boot add no second stream.
    core.simulator_screenshot(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    following(&sims).await;
    wait::settle().await;
    let feed = sender(&sims);
    feed.send(line("error", "Login failed: 401"))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    feed.send(line("default", "Loaded 3 items"))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let page = until(&core, Some(&me), |e| e.len() == 2).await;
    assert_eq!(page.entries[0].text, "Demo: Login failed: 401");
    assert_eq!(page.entries[0].level, LogLevel::Error);
    assert_eq!(page.entries[1].level, LogLevel::Info);
    let source = &page.sources[0];
    assert_eq!(
        (source.label.as_str(), source.session.as_ref()),
        ("Simulator", Some(&me.session))
    );

    tokio::time::pause();
    *sims.crashes.lock().unwrap_or_else(|e| e.into_inner()) = vec![SimCrash {
        id: "Demo-1.ips".into(),
        time: "t".into(),
        app: "Demo".into(),
        bundle: None,
        exception: "EXC_CRASH (SIGABRT)".into(),
        reason: None,
        frames: vec!["Demo main + 1".into()],
    }];
    tokio::time::advance(std::time::Duration::from_secs(6)).await;
    let page = until(&core, Some(&me), |e| e.len() == 3).await;
    assert_eq!(
        page.entries[2].text,
        "Demo crashed: EXC_CRASH (SIGABRT) at Demo main + 1"
    );
    assert_eq!(page.entries[2].level, LogLevel::Error);
    tokio::time::advance(std::time::Duration::from_secs(6)).await;
    let page = until(&core, Some(&me), |e| e.len() == 3).await;
    assert_eq!(page.entries.len(), 3, "a crash is told once");

    // Stopped: the source ends, its lines stay.
    core.simulator_shutdown(&me, &iphone())
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let after = read(&core, Some(&me)).await;
    assert!(after.sources[0].ended);
    assert_eq!(after.entries.len(), 3);
}

#[tokio::test]
async fn a_simulator_started_from_the_tab_writes_into_the_projects_log() {
    let (core, _, sims) = fixture(&["App.xcodeproj/x"], FakeSimulators::mac()).await;
    call(
        &core,
        json!({"method": "simulator.boot", "params": {"device": super::IPHONE, "project": "p1"}}),
    )
    .await
    .unwrap_or_else(|e| panic!("{e:?}"));
    following(&sims).await;
    sender(&sims)
        .send(line("info", "ready"))
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let page = until(&core, None, |e| e.len() == 1).await;
    assert_eq!(page.sources[0].session, None);
    // The stream ending (the simulator stopped elsewhere) ends the source.
    sims.follows
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    wait::until_async("the source ended", async || page_ended(&core).await).await;
}

async fn page_ended(core: &Core) -> bool {
    read(core, None).await.sources.iter().all(|s| s.ended)
}
