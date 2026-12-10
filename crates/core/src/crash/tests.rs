use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::json;

use crate::Core;
use crate::fakes::{FakeCrashReports, MemoryFs, MemoryProjects};
use crate::protocol::info::{CrashReport, CrashState, InfoResponse};
use crate::protocol::projects::{ProjectState, ProjectsResponse};
use crate::protocol::{Request, Response};

fn core_with(reports: Arc<FakeCrashReports>) -> Core {
    Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .fs(Arc::new(MemoryFs::default()))
        .crash_reports(reports)
        .build()
}

async fn call(core: &Core, json: serde_json::Value) -> Response {
    let request: Request = serde_json::from_value(json).unwrap_or_else(|e| panic!("{e}"));
    core.handle(request)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"))
}

async fn crash(core: &Core) -> CrashState {
    match call(core, json!({"method": "info.crash"})).await {
        Response::Info(InfoResponse::Crash(state)) => state,
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn the_last_report_shows_until_the_person_closes_it() {
    let report = CrashReport {
        at_ms: 5,
        text: "panicked".into(),
    };
    let reports = Arc::new(FakeCrashReports {
        last: Some(report.clone()).into(),
        ..FakeCrashReports::default()
    });
    let core = core_with(reports);
    assert_eq!(crash(&core).await.report, Some(report));
    call(&core, json!({"method": "info.dismiss_crash"})).await;
    assert_eq!(crash(&core).await, CrashState::default());
}

#[tokio::test]
async fn without_the_service_nothing_crashed() {
    let core = Core::builder("test").build();
    assert_eq!(crash(&core).await, CrashState::default());
    call(
        &core,
        json!({"method": "info.window_error", "params": {"text": "x"}}),
    )
    .await;
}

#[tokio::test]
async fn window_errors_are_kept_without_secrets_and_only_the_first_twenty() {
    let reports = Arc::new(FakeCrashReports::default());
    let core = core_with(reports.clone());
    let text = "TypeError: x is null\nAuthorization: Bearer abcdefghijklmnopqrstuvwxyz0123456789";
    for _ in 0..25 {
        call(
            &core,
            json!({"method": "info.window_error", "params": {"text": text}}),
        )
        .await;
    }
    let added = reports.added.lock().expect("lock").clone();
    assert_eq!(added.len(), 20);
    assert!(added[0].starts_with("== Window error at "), "{}", added[0]);
    assert!(added[0].contains("TypeError: x is null"), "{}", added[0]);
    assert!(!added[0].contains("abcdefghijklmnop"), "{}", added[0]);
}

#[tokio::test]
async fn a_safe_start_leaves_tabs_out_until_the_window_writes_them() {
    let reports = Arc::new(FakeCrashReports {
        safe_start: true,
        ..FakeCrashReports::default()
    });
    let core = core_with(reports);
    assert!(crash(&core).await.safe_start);
    let Response::Projects(ProjectsResponse::Project(project)) = call(
        &core,
        json!({"method": "projects.add", "params": {"root": crate::test_path!("/work/a")}}),
    )
    .await
    else {
        panic!("not added");
    };
    let set = |state: serde_json::Value| json!({"method": "projects.set_state", "params": {"id": project.id.0, "state": state}});
    call(
        &core,
        set(json!({"open_files": ["a.rs"], "active_file": "a.rs", "expanded_dirs": ["src"]})),
    )
    .await;
    // Stored before this run: the store is written directly in a real start.
    core.crash().tabs_written.lock().expect("lock").clear();
    let get = json!({"method": "projects.get_state", "params": {"id": project.id.0}});
    let state = |response| match response {
        Response::Projects(ProjectsResponse::State(state)) => state,
        other => panic!("unexpected {other:?}"),
    };
    let without_tabs = ProjectState {
        expanded_dirs: vec!["src".into()],
        ..ProjectState::default()
    };
    // The tree asks first, then the editor: neither gets the tabs.
    assert_eq!(state(call(&core, get.clone()).await), without_tabs);
    assert_eq!(state(call(&core, get.clone()).await), without_tabs);
    // Folders alone do not count as the window's tabs.
    call(&core, set(json!({"expanded_dirs": ["src", "lib"]}))).await;
    assert!(state(call(&core, get.clone()).await).open_files.is_empty());
    // The second editor group's write counts as the window's tabs.
    call(
        &core,
        set(json!({"second_group": {"open_files": ["c.rs"]}})),
    )
    .await;
    assert_eq!(
        state(call(&core, get.clone()).await)
            .second_group
            .map(|g| g.open_files),
        Some(vec!["c.rs".to_owned()])
    );
    call(&core, set(json!({"open_files": ["b.rs"]}))).await;
    assert_eq!(state(call(&core, get).await).open_files, ["b.rs"]);
}

#[test]
fn a_long_window_error_is_cut_at_a_character() {
    // Byte 4096 falls inside a three-byte character.
    let text = format!("a{}", "€".repeat(5_000));
    let entry = super::window_entry(SystemTime::UNIX_EPOCH, &text);
    let kept = entry.lines().nth(1).expect("text line");
    assert!((4_090..=4_096).contains(&kept.len()), "{}", kept.len());
    assert!(kept.ends_with('€'));
}

#[test]
fn odd_text_never_breaks_an_entry() {
    for text in [
        "",
        "Cookie:",
        "\"Authorization\": \"",
        "日本語=",
        "\u{0}\u{fffd}",
        "Bearer ",
        "a\r\n\t",
    ] {
        let _ = super::window_entry(SystemTime::UNIX_EPOCH, text);
        let _ = super::panic_entry(SystemTime::UNIX_EPOCH, None, text, Some(text), text);
    }
}

#[test]
fn a_panic_entry_names_the_thread_and_place_without_secrets() {
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_765_000_000);
    let entry = super::panic_entry(
        at,
        Some("tokio-runtime-worker"),
        "token ghp_abcdefghijklmnopqrstuvwxyz0123456789 was bad",
        Some("crates/core/src/x.rs:3:5"),
        "   0: ovra_core::x\n",
    );
    insta::assert_snapshot!(entry);
}
