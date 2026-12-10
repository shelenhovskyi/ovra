use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use super::{DAY_MS, tick};
use crate::Core;
use crate::fakes::{FakeBackups, MemoryProjects, RecordingOpener};
use crate::protocol::agents::AgentSettings;
use crate::protocol::info::{BackupState, Imported, InfoRequest, InfoResponse};
use crate::protocol::policy::Policy;
use crate::protocol::{ErrorCode, Request, Response};
use crate::services::{ImportedData, ProjectStore};

const START: u64 = 1_800_000_000_000;

fn core(backups: &Arc<FakeBackups>, opener: &Arc<RecordingOpener>) -> Core {
    backups.now.store(START, Ordering::SeqCst);
    Core::builder("test")
        .backups(backups.clone())
        .opener(opener.clone())
        .data_dir(PathBuf::from(crate::test_path!("/data")))
        .build()
}

async fn ask(core: &Core, request: InfoRequest) -> Result<BackupState, ErrorCode> {
    match core.handle(Request::Info(request)).await {
        Ok(Response::Info(InfoResponse::Backups(state))) => Ok(state),
        Ok(other) => panic!("{other:?}"),
        Err(e) => Err(e.code),
    }
}

/// Waits for the copies made so far to be `n`.
async fn made(backups: &FakeBackups, n: usize) {
    for _ in 0..2000 {
        if backups.made.lock().map(|m| m.len()).unwrap_or(0) == n {
            tokio::time::sleep(Duration::from_millis(1)).await;
            return;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    panic!("not {n} copies");
}

#[tokio::test]
async fn a_copy_at_start_then_at_most_one_a_day() {
    let backups = Arc::new(FakeBackups::default());
    let opener = Arc::new(RecordingOpener::default());
    let core = core(&backups, &opener);
    made(&backups, 1).await;
    assert_eq!(
        ask(&core, InfoRequest::Backups).await,
        Ok(BackupState {
            on: true,
            last_ms: Some(START),
        })
    );
    // Later the same day: none.
    tick(&core, START + DAY_MS / 2, true);
    made(&backups, 1).await;
    // A day later, while idle: the next.
    backups.now.store(START + DAY_MS, Ordering::SeqCst);
    tick(&core, START + DAY_MS, true);
    made(&backups, 2).await;
    assert_eq!(
        ask(&core, InfoRequest::Backups).await.map(|s| s.last_ms),
        Ok(Some(START + DAY_MS))
    );

    assert!(ask(&core, InfoRequest::ShowBackups).await.is_ok());
    let revealed = opener
        .revealed
        .lock()
        .map(|r| r.clone())
        .unwrap_or_default();
    assert_eq!(
        revealed,
        [PathBuf::from(crate::test_path!("/data")).join("backups")]
    );
}

#[tokio::test]
async fn without_the_service_there_are_none() {
    let core = Core::builder("test").build();
    assert_eq!(
        ask(&core, InfoRequest::Backups).await,
        Ok(BackupState::default())
    );
    assert_eq!(
        ask(&core, InfoRequest::ShowBackups).await,
        Err(ErrorCode::Unavailable)
    );
}

async fn call(core: &Core, request: InfoRequest) -> Result<InfoResponse, ErrorCode> {
    match core.handle(Request::Info(request)).await {
        Ok(Response::Info(response)) => Ok(response),
        Ok(Response::Ok(_)) => Ok(InfoResponse::Backups(BackupState::default())),
        Ok(other) => panic!("{other:?}"),
        Err(e) => Err(e.code),
    }
}

#[tokio::test]
async fn an_export_carries_the_ui_and_a_received_file_is_kept() {
    let backups = Arc::new(FakeBackups::default());
    let opener = Arc::new(RecordingOpener::default());
    let core = core(&backups, &opener);
    let ui = BTreeMap::from([("ovra.look".to_owned(), "{}".to_owned())]);
    let exported = call(&core, InfoRequest::Export { ui: ui.clone() }).await;
    assert_eq!(
        exported,
        Ok(InfoResponse::Exported {
            name: "e1.ovra".into()
        })
    );
    assert_eq!(
        backups.exports.lock().map(|e| e.clone()).ok(),
        Some(vec![ui])
    );
    assert!(call(&core, InfoRequest::ShowExports).await.is_ok());
    let revealed = opener
        .revealed
        .lock()
        .map(|r| r.clone())
        .unwrap_or_default();
    assert_eq!(
        revealed,
        [PathBuf::from(crate::test_path!("/data")).join("exports")]
    );

    let received = call(
        &core,
        InfoRequest::ReceiveImport {
            data: "AQID".into(),
        },
    )
    .await;
    assert_eq!(
        received,
        Ok(InfoResponse::ImportReady {
            name: "i1.ovra".into()
        })
    );
    assert_eq!(
        backups.received.lock().map(|r| r.clone()).ok(),
        Some(vec![vec![1, 2, 3]])
    );
    for data in [
        "not base64!".to_owned(),
        "A".repeat(super::MAX_RECEIVED + 4),
    ] {
        assert_eq!(
            call(&core, InfoRequest::ReceiveImport { data }).await,
            Err(ErrorCode::BadRequest)
        );
    }
}

#[tokio::test]
async fn an_import_backs_up_first_then_adds_with_a_new_projects_policy() {
    let backups = Arc::new(FakeBackups::default());
    let opener = Arc::new(RecordingOpener::default());
    let projects = Arc::new(MemoryProjects::default());
    backups.now.store(START, Ordering::SeqCst);
    let core = Core::builder("test")
        .backups(backups.clone())
        .opener(opener)
        .projects(projects.clone())
        .data_dir(PathBuf::from(crate::test_path!("/data")))
        .build();
    // The copy made at start, so the import's is the second.
    made(&backups, 1).await;
    // What the store's import inserted.
    let app = projects
        .add(std::path::Path::new(crate::test_path!("/work/app")))
        .unwrap_or_else(|e| panic!("{e}"));
    let from = AgentSettings {
        plans: BTreeMap::from([(app.id.clone(), true)]),
        ..AgentSettings::default()
    };
    *backups.merged.lock().unwrap_or_else(|e| e.into_inner()) = ImportedData {
        added: vec![app.id.clone()],
        missing: vec![app.id.clone()],
        agents: Some(from),
        groups: None,
        ui: BTreeMap::from([("ovra.look".to_owned(), "{}".to_owned())]),
    };
    let done = call(
        &core,
        InfoRequest::Import {
            name: "i1.ovra".into(),
        },
    )
    .await;
    assert_eq!(
        done,
        Ok(InfoResponse::Imported(Imported {
            added: vec![app.clone()],
            missing: vec![app.id.clone()],
            ui: BTreeMap::from([("ovra.look".to_owned(), "{}".to_owned())]),
        }))
    );
    assert_eq!(
        backups.imported.lock().map(|i| i.clone()).ok(),
        Some(vec![("i1.ovra".to_owned(), 2)])
    );
    assert_ne!(projects.policy(&app.id), Ok(Policy::default()));
    assert_eq!(
        projects.agent_settings().map(|s| s.plans),
        Ok(BTreeMap::from([(app.id, true)]))
    );
}
