use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use super::{DAY_MS, tick};
use crate::Core;
use crate::fakes::{FakeBackups, RecordingOpener};
use crate::protocol::info::{BackupState, InfoRequest, InfoResponse};
use crate::protocol::{ErrorCode, Request, Response};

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
