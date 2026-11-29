//! The last step of a review: only what the session's latest turn changed.

use super::*;
use crate::protocol::review::FileChange;

async fn last_step(core: &Core, id: &str) -> Vec<(String, ChangeKind, u32, u32)> {
    let response = ok(
        core,
        json!({"method": "review.last_step", "params": {"id": id}}),
    )
    .await;
    let Response::Review(ReviewResponse::LastStep { files }) = response else {
        panic!("unexpected {response:?}");
    };
    let mut seen: Vec<_> = files
        .into_iter()
        .map(|f: FileChange| (f.path, f.kind, f.additions, f.deletions))
        .collect();
    seen.sort_by(|a, b| a.0.cmp(&b.0));
    seen
}

async fn step_diff(core: &Core, id: &str, path: &str) -> String {
    let response = ok(
        core,
        json!({"method": "review.diff", "params": {"id": id, "path": path, "last_step": true}}),
    )
    .await;
    let Response::Review(ReviewResponse::Diff { patch, .. }) = response else {
        panic!("unexpected {response:?}");
    };
    patch
}

/// Waits until the item of `session` has a last step.
async fn until_step(core: &Core, rx: &mut broadcast::Receiver<Event>, session: &str) -> ReviewItem {
    loop {
        let item = reviews(core)
            .await
            .into_iter()
            .find(|i| i.session.0 == session);
        if let Some(item) = item.filter(|i| i.last_step) {
            return item;
        }
        if Core::next_event(rx).await.is_none() {
            panic!("core closed");
        }
    }
}

#[tokio::test]
async fn after_asking_for_changes_a_workers_last_step_shows_only_them() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    start_task(&f.core, 3).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, "w", "x", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, "s2", AgentStatus::Idle).await;
    f.wt.put(&worker.worktree, "a.rs", "two\n");
    f.wt.put(&worker.worktree, "b.rs", "first\n");
    let first = reviews(&f.core).await;
    assert!(!first[0].last_step, "one turn: all changes are its step");
    let none = json!({"method": "review.last_step", "params": {"id": "r1"}});
    assert_eq!(code(call(&f.core, none).await), ErrorCode::NotFound);

    ok(
        &f.core,
        json!({"method": "review.comment", "params": {"id": "r1", "text": "more"}}),
    )
    .await;
    until_step(&f.core, &mut rx, "s2").await;
    until(&mut rx, "s2", AgentStatus::Idle).await;
    f.wt.put(&worker.worktree, "b.rs", "first\nsecond\n");
    f.wt.put(&worker.worktree, "c.rs", "new\n");

    let all = reviews(&f.core).await;
    assert_eq!(all[0].files.len(), 3, "the item still has every change");
    assert_eq!(
        last_step(&f.core, "r1").await,
        [
            ("b.rs".to_owned(), ChangeKind::Modified, 1, 0),
            ("c.rs".to_owned(), ChangeKind::Added, 1, 0),
        ]
    );
    let patch = step_diff(&f.core, "r1", "b.rs").await;
    assert!(patch.contains("+second"), "{patch}");
    // From the step's start, where b.rs held the first line already.
    assert!(patch.contains("-first"), "{patch}");
}

#[tokio::test]
async fn a_direct_sessions_last_step_is_its_latest_turn() {
    let f = DirectFx::start().await;
    f.direct_writes("x.rs", "one\n").await;
    let direct = |items: Vec<ReviewItem>| {
        items
            .into_iter()
            .find(|i| i.mode == SessionMode::Direct)
            .unwrap_or_else(|| panic!("no direct item"))
    };
    let item = direct(reviews(&f.core).await);
    assert!(!item.last_step);

    // The fake direct agent never ends a turn: the next message starts
    // the next one all the same.
    let send = json!({"method": "agents.send", "params": {"session": "s3", "text": "and y"}});
    ok(&f.core, send).await;
    f.direct_writes("y.rs", "two\n").await;
    let item = direct(reviews(&f.core).await);
    assert!(item.last_step);
    assert_eq!(item.files.len(), 2);
    assert_eq!(
        last_step(&f.core, &item.id.0).await,
        [("y.rs".to_owned(), ChangeKind::Added, 1, 0)]
    );
}
