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
async fn a_safe_start_leaves_each_projects_tabs_out_once() {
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
    call(
        &core,
        json!({"method": "projects.set_state", "params": {"id": project.id.0,
            "state": {"open_files": ["a.rs"], "active_file": "a.rs", "expanded_dirs": ["src"]}}}),
    )
    .await;
    let get = json!({"method": "projects.get_state", "params": {"id": project.id.0}});
    let state = |response| match response {
        Response::Projects(ProjectsResponse::State(state)) => state,
        other => panic!("unexpected {other:?}"),
    };
    assert_eq!(
        state(call(&core, get.clone()).await),
        ProjectState {
            expanded_dirs: vec!["src".into()],
            ..ProjectState::default()
        }
    );
    assert_eq!(state(call(&core, get).await).open_files, ["a.rs"]);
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
