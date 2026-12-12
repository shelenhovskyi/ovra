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
    list(&f).await;
    after(120).await;
    assert!(lock(&f.forge.created).is_empty());
    assert!(lock(&f.forge.pushed).is_empty());
    // The discard ended the wait: nothing tried it again to say it failed.
    assert_eq!(board(&f.core), [WAITS.to_owned()]);
}

#[tokio::test(start_paused = true)]
async fn work_changed_while_its_push_waited_is_not_pushed_and_the_board_says_why() {
    let f = fx("pull_request").await;
    offline(&f, true);
    assert_eq!(code(keep(&f.core).await), Some(ErrorCode::Offline));
    // The agent's copy changes: the Keep was of what the person saw then.
    f.wt.put(dir(), "b.rs", "three\n");
    offline(&f, false);
    after(61).await;
    assert!(lock(&f.forge.pushed).is_empty());
    let said = board(&f.core);
    assert!(
        said.iter()
            .any(|l| l.starts_with("The kept work was not pushed: ")),
        "{said:?}"
    );
}

/// A task whose two parts (`s2`, then `s3`) were each kept while the
/// remote could not be reached; the network is still away.
async fn two_parts_kept_without_network() -> Fx {
    use crate::protocol::agents::{AgentStatus, AgentsEvent};
    use crate::protocol::projects::ProjectId;
    use crate::services::{ToolCaller, ToolRole};
    let f = fx_in(vec![vec![Step::Say("done")], vec![Step::Say("done")]], None).await;
    ok(
        &f.core,
        json!({"method": "team.set_more", "params": {"project": "p1",
            "more": {"lands": "pull_request"}}}),
    )
    .await;
    offline(&f, true);
    assert_eq!(code(keep(&f.core).await), Some(ErrorCode::Offline));
    let boss = ToolCaller {
        session: SessionId("s1".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Coordinator,
    };
    let mut rx = f.core.subscribe();
    let second = f.core.spawn_agent(&boss, "v", "add c", false).await;
    assert!(second.is_ok(), "{second:?}");
    loop {
        match Core::next_event(&mut rx).await {
            Some(crate::protocol::Event::Agents(AgentsEvent::Status {
                session, status, ..
            })) if session.0 == "s3" && status == AgentStatus::Idle => break,
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
    f.wt.put(dir().with_file_name("v"), "c.rs", "five\n");
    let listed = ok(
        &f.core,
        json!({"method": "review.list", "params": {"project": "p1"}}),
    )
    .await;
    let Response::Review(crate::protocol::review::ReviewResponse::List(items)) = listed else {
        panic!("no list");
    };
    let shown = items.into_iter().find(|i| i.session.0 == "s3");
    let shown = shown.unwrap_or_else(|| panic!("no item of s3"));
    let keep = json!({"method": "review.approve", "params": {
        "id": shown.id.0, "commit": null, "fingerprint": shown.fingerprint}});
    assert_eq!(code(call(&f.core, keep).await), Some(ErrorCode::Offline));
    f
}

/// Every review item of the project as the inbox shows it.
async fn items(f: &Fx) -> Vec<crate::protocol::review::ReviewItem> {
    let listed = ok(
        &f.core,
        json!({"method": "review.list", "params": {"project": "p1"}}),
    )
    .await;
    let Response::Review(crate::protocol::review::ReviewResponse::List(items)) = listed else {
        panic!("no list");
    };
    items
}

#[tokio::test(start_paused = true)]
async fn two_parts_kept_without_network_both_go_out_once_it_is_back() {
    let f = two_parts_kept_without_network().await;
    offline(&f, false);
    after(61).await;
    // One pull request, with each part's work on it.
    assert_eq!(lock(&f.forge.created).len(), 1);
    assert_eq!(lock(&f.forge.pushed).len(), 2);
    assert_eq!(board(&f.core).iter().filter(|l| *l == WAITS).count(), 1);
}

#[tokio::test(start_paused = true)]
async fn two_parts_that_waited_across_a_restart_each_go_out_once() {
    let f = two_parts_kept_without_network().await;
    let f = f.restart();
    offline(&f, false);
    // The project opens: each part is tried, once, as its own Keep. The
    // first push hangs until both tries have started.
    let gate = std::sync::Arc::new(tokio::sync::Semaphore::new(0));
    *lock(&f.forge.hold_pushes) = Some(gate.clone());
    list(&f).await;
    after(5).await;
    gate.add_permits(10);
    after(16 * 60).await;
    assert_eq!(lock(&f.forge.created).len(), 1);
    assert_eq!(lock(&f.forge.pushed).len(), 2);
    let said = board(&f.core);
    assert!(
        !said
            .iter()
            .any(|l| l.starts_with("The kept work was not pushed")),
        "{said:?}"
    );
    let states: Vec<_> = items(&f).await.into_iter().map(|i| i.state).collect();
    assert_eq!(states, [ReviewState::Published, ReviewState::Published]);
}

#[tokio::test(start_paused = true)]
async fn a_try_that_waited_behind_the_persons_keep_says_nothing_false() {
    let f = fx("pull_request").await;
    offline(&f, true);
    assert_eq!(code(keep(&f.core).await), Some(ErrorCode::Offline));
    offline(&f, false);
    // The person keeps again before the one-minute try; its push hangs
    // until the try is out and waits behind it.
    let gate = std::sync::Arc::new(tokio::sync::Semaphore::new(0));
    *lock(&f.forge.hold_pushes) = Some(gate.clone());
    after(50).await;
    let core = f.core.clone();
    let shown = item(&f.core).await;
    let pressed = tokio::spawn(async move {
        let keep = json!({"method": "review.approve", "params": {
            "id": shown.id.0, "commit": null, "fingerprint": shown.fingerprint}});
        call(&core, keep).await
    });
    after(20).await;
    gate.add_permits(10);
    let pressed = pressed.await.unwrap_or_else(|e| panic!("{e}"));
    assert!(pressed.is_ok(), "{pressed:?}");
    after(5).await;
    assert_eq!(lock(&f.forge.created).len(), 1);
    assert_eq!(lock(&f.forge.pushed).len(), 1);
    let said = board(&f.core);
    assert!(
        !said
            .iter()
            .any(|l| l.starts_with("The kept work was not pushed")),
        "{said:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn ovras_own_keep_that_waited_is_held_again_by_a_rule_made_meanwhile() {
    let f = fx("pull_request").await;
    let auto = json!({"method": "agents.set_access",
        "params": {"session": "s2", "level": "auto"}});
    ok(&f.core, auto).await;
    offline(&f, true);
    let waited = ovras_keep(&f).await;
    assert_eq!(waited.state, ReviewState::Open);
    assert_eq!(board(&f.core), [WAITS.to_owned()]);
    // The person stops agents' pushes to the branch while it waits.
    let deny = json!({"method": "policy.set", "params": {"project": "p1",
        "policy": {"rules": [{"tool": "Push", "match": "origin ovra/*", "action": "deny"}]}}});
    ok(&f.core, deny).await;
    offline(&f, false);
    after(61).await;
    assert!(lock(&f.forge.pushed).is_empty());
    let now = item(&f.core).await;
    assert_eq!(now.state, ReviewState::Open);
    assert_eq!(now.held, Some(crate::protocol::review::Held::Push));
    let said = board(&f.core);
    assert!(
        said.iter()
            .any(|l| l.starts_with("The kept work was not pushed: Ovra does not push")),
        "{said:?}"
    );
}
