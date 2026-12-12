//! A Keep whose push cannot reach the remote waits for the network and
//! goes out by itself (`land::offline`).

use std::time::Duration;

use super::*;

fn offline(f: &Fx, on: bool) {
    *lock(&f.forge.offline) = on;
}

async fn list(f: &Fx) {
    ok(
        &f.core,
        json!({"method": "review.list", "params": {"project": "p1"}}),
    )
    .await;
}

async fn after(seconds: u64) {
    tokio::time::sleep(Duration::from_secs(seconds)).await;
}

const WAITS: &str = "Waiting for the network to push.";

#[tokio::test(start_paused = true)]
async fn a_keep_without_network_waits_and_goes_out_by_itself_once_it_is_back() {
    let f = fx("pull_request").await;
    offline(&f, true);
    let kept = keep(&f.core).await;
    let e = kept
        .err()
        .unwrap_or_else(|| panic!("kept without a network"));
    assert_eq!(e.code, ErrorCode::Offline);
    assert!(e.message.contains("pushes it by itself"), "{}", e.message);
    assert_eq!(item(&f.core).await.state, ReviewState::Open);
    assert_eq!(board(&f.core), [WAITS.to_owned()]);

    offline(&f, false);
    after(61).await;
    let now = item(&f.core).await;
    assert_eq!(now.state, ReviewState::Published);
    assert_eq!(lock(&f.forge.created).len(), 1);
    // Said once, however many tries it took.
    assert_eq!(board(&f.core).iter().filter(|l| *l == WAITS).count(), 1);
}

#[tokio::test(start_paused = true)]
async fn it_tries_after_one_four_and_fifteen_minutes_then_when_the_project_opens() {
    let f = fx("pull_request").await;
    offline(&f, true);
    assert_eq!(code(keep(&f.core).await), Some(ErrorCode::Offline));
    // The tries at 1, 5 and 20 minutes fail too.
    after(21 * 60).await;
    offline(&f, false);
    // No timer is left: nothing goes out by itself.
    after(60 * 60).await;
    assert!(lock(&f.forge.created).is_empty());
    // The project's reviews are read (it opens): it goes out then.
    list(&f).await;
    after(1).await;
    assert_eq!(item(&f.core).await.state, ReviewState::Published);
    assert_eq!(lock(&f.forge.created).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_network_back_before_a_later_timer_still_goes_out_at_that_timer() {
    let f = fx("pull_request").await;
    offline(&f, true);
    assert_eq!(code(keep(&f.core).await), Some(ErrorCode::Offline));
    // The first try, at one minute, fails; the next is four minutes on.
    after(90).await;
    offline(&f, false);
    after(3 * 60).await;
    assert!(lock(&f.forge.created).is_empty());
    after(60).await;
    assert_eq!(lock(&f.forge.created).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn work_discarded_while_its_push_waited_is_not_pushed_and_the_wait_ends() {
    let f = fx("pull_request").await;
    offline(&f, true);
    assert_eq!(code(keep(&f.core).await), Some(ErrorCode::Offline));
    let id = item(&f.core).await.id.0;
    ok(
        &f.core,
        json!({"method": "review.reject", "params": {"id": id}}),
    )
    .await;
    offline(&f, false);
    after(61).await;
    assert!(lock(&f.forge.created).is_empty());
    assert!(lock(&f.forge.pushed).is_empty());
    let said = board(&f.core);
    assert!(
        said.iter()
            .any(|l| l.starts_with("The kept work was not pushed: ")),
        "{said:?}"
    );
    // Nothing waits any more: the project opening tries nothing.
    let lines = said.len();
    list(&f).await;
    after(120).await;
    assert_eq!(board(&f.core).len(), lines);
}
