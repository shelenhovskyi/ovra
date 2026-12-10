use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::{CHANNEL_FILE, NEW_FILE};
use crate::Core;
use crate::fakes::FakeUpdates;
use crate::protocol::update::{Release, UpdateChannel, UpdateRequest, UpdateResponse, UpdateState};
use crate::protocol::{ErrorCode, Request, Response};

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A data folder of its own, removed when dropped.
struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "ovra-update-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn core(updates: &Arc<FakeUpdates>, dir: &Dir) -> Core {
    Core::builder("test")
        .updates(updates.clone())
        .data_dir(dir.0.clone())
        .build()
}

async fn ask(core: &Core, request: UpdateRequest) -> Result<UpdateState, ErrorCode> {
    match core.handle(Request::Update(request)).await {
        Ok(Response::Update(UpdateResponse::State(state))) => Ok(state),
        Ok(other) => panic!("{other:?}"),
        Err(e) => Err(e.code),
    }
}

fn release(version: &str, notes: &str) -> Option<Release> {
    Some(Release {
        version: version.into(),
        notes: notes.into(),
    })
}

#[tokio::test]
async fn a_build_without_updates_says_so_and_refuses() {
    let core = Core::builder("test").build();
    let state = ask(&core, UpdateRequest::Get).await.expect("get");
    assert!(!state.available);
    assert_eq!(state.version, VERSION);
    for request in [
        UpdateRequest::Check,
        UpdateRequest::SetChannel {
            channel: UpdateChannel::Beta,
        },
        UpdateRequest::Restart,
    ] {
        assert_eq!(ask(&core, request).await, Err(ErrorCode::Unavailable));
    }
}

#[tokio::test]
async fn a_found_build_waits_for_restart_then_says_whats_new_once() {
    let dir = Dir::new();
    let updates = Arc::new(FakeUpdates::default());
    let core = core(&updates, &dir);
    assert_eq!(
        ask(&core, UpdateRequest::Restart).await,
        Err(ErrorCode::Conflict)
    );
    let state = ask(&core, UpdateRequest::Check).await.expect("check");
    assert_eq!((state.ready, state.problem), (None, None));
    assert!(state.checked_at_ms.is_some());

    updates.publish(UpdateChannel::Stable, VERSION, "- Faster");
    let state = ask(&core, UpdateRequest::Check).await.expect("check");
    assert_eq!(state.ready, release(VERSION, "- Faster"));
    assert_eq!(updates.installed.load(Ordering::Relaxed), 0);

    ask(&core, UpdateRequest::Restart).await.expect("restart");
    assert_eq!(updates.installed.load(Ordering::Relaxed), 1);
    drop(core);

    // The next start runs the installed version.
    let core = self::core(&updates, &dir);
    let state = ask(&core, UpdateRequest::Get).await.expect("get");
    assert_eq!(state.whats_new, release(VERSION, "- Faster"));
    let state = ask(&core, UpdateRequest::Seen).await.expect("seen");
    assert_eq!(state.whats_new, None);
    assert!(!dir.0.join(NEW_FILE).exists());
}

#[tokio::test]
async fn whats_new_of_an_install_that_did_not_happen_is_dropped() {
    let dir = Dir::new();
    std::fs::write(
        dir.0.join(NEW_FILE),
        r#"{"version":"999.0.0","notes":"never installed"}"#,
    )
    .expect("write");
    let updates = Arc::new(FakeUpdates::default());
    let core = core(&updates, &dir);
    let state = ask(&core, UpdateRequest::Get).await.expect("get");
    assert_eq!(state.whats_new, None);
    assert!(!dir.0.join(NEW_FILE).exists());
}

#[tokio::test]
async fn the_channel_is_kept_and_a_build_from_the_other_is_dropped() {
    let dir = Dir::new();
    let updates = Arc::new(FakeUpdates::default());
    updates.publish(UpdateChannel::Beta, "9.0.0-beta.1", "");
    let core = core(&updates, &dir);
    assert_eq!(
        ask(&core, UpdateRequest::Get).await.map(|s| s.channel),
        Ok(UpdateChannel::Stable)
    );

    let state = ask(
        &core,
        UpdateRequest::SetChannel {
            channel: UpdateChannel::Beta,
        },
    )
    .await
    .expect("beta");
    assert_eq!(state.channel, UpdateChannel::Beta);
    assert_eq!(state.ready, release("9.0.0-beta.1", ""));
    assert_eq!(
        std::fs::read_to_string(dir.0.join(CHANNEL_FILE))
            .ok()
            .as_deref(),
        Some("beta")
    );
    drop(core);
    let core = self::core(&updates, &dir);
    assert_eq!(
        ask(&core, UpdateRequest::Get).await.map(|s| s.channel),
        Ok(UpdateChannel::Beta)
    );

    // Back to the build's own channel: no file, and Beta's build is not Stable's.
    let state = ask(
        &core,
        UpdateRequest::SetChannel {
            channel: UpdateChannel::Stable,
        },
    )
    .await
    .expect("stable");
    assert_eq!((state.channel, state.ready), (UpdateChannel::Stable, None));
    assert!(!dir.0.join(CHANNEL_FILE).exists());
    assert_eq!(
        *updates.fetched.lock().expect("fetched"),
        [UpdateChannel::Beta, UpdateChannel::Stable]
    );
}

#[tokio::test]
async fn a_beta_build_starts_on_beta() {
    let dir = Dir::new();
    let updates = Arc::new(FakeUpdates::built_on(UpdateChannel::Beta));
    let core = core(&updates, &dir);
    assert_eq!(
        ask(&core, UpdateRequest::Get).await.map(|s| s.channel),
        Ok(UpdateChannel::Beta)
    );
}

#[tokio::test]
async fn a_failed_look_says_why_until_one_succeeds() {
    let dir = Dir::new();
    let updates = Arc::new(FakeUpdates::default());
    let core = core(&updates, &dir);
    updates.fail(Some("Could not reach github.com"));
    let state = ask(&core, UpdateRequest::Check).await.expect("check");
    assert_eq!(state.problem.as_deref(), Some("Could not reach github.com"));
    assert!(!state.busy);
    updates.fail(None);
    let state = ask(&core, UpdateRequest::Check).await.expect("check");
    assert_eq!(state.problem, None);
}

#[tokio::test]
async fn a_phone_cannot_reach_updates() {
    let dir = Dir::new();
    let updates = Arc::new(FakeUpdates::default());
    let core = core(&updates, &dir);
    let phone = core.connect_phone("Pixel");
    let refused = phone.handle(Request::Update(UpdateRequest::Get)).await;
    assert!(refused.is_err());
}

#[tokio::test(start_paused = true)]
async fn looks_a_minute_after_start_then_every_six_hours() {
    let dir = Dir::new();
    let updates = Arc::new(FakeUpdates::default());
    let core = core(&updates, &dir);
    core.look_for_updates();
    core.look_for_updates();
    let looks = || updates.fetched.lock().map(|f| f.len()).unwrap_or(0);
    tokio::time::sleep(Duration::from_secs(59)).await;
    assert_eq!(looks(), 0);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(looks(), 1);
    tokio::time::sleep(Duration::from_secs(6 * 60 * 60)).await;
    assert_eq!(looks(), 2);
}

#[tokio::test]
async fn a_failed_install_says_why_and_fetches_the_build_again() {
    let dir = Dir::new();
    let updates = Arc::new(FakeUpdates::default());
    updates.publish(UpdateChannel::Stable, "99.0.0", "");
    let core = core(&updates, &dir);
    ask(&core, UpdateRequest::Check).await.expect("check");
    updates.fail(Some("The disk is full"));
    let state = ask(&core, UpdateRequest::Restart).await.expect("restart");
    assert_eq!(state.problem.as_deref(), Some("The disk is full"));
    assert_eq!(state.ready, None);
    assert!(!dir.0.join(NEW_FILE).exists());
    updates.fail(None);
    let state = ask(&core, UpdateRequest::Check).await.expect("check");
    assert_eq!(state.ready, release("99.0.0", ""));
}
