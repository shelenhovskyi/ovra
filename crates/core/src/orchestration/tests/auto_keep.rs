//! Ovra keeps a task's changes for the person (`docs/specs/auto-keep.md`).

use super::*;
use crate::orchestration::auto_keep;

/// A task whose one idle worker, `s2`, wrote `files` in its copy.
async fn worker(f: &Fx, files: &[(&str, &str)]) {
    let mut rx = f.core.subscribe();
    start_task(&f.core, 3).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, "w", "x", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, "s2", AgentStatus::Idle).await;
    for (path, text) in files {
        f.wt.put(&worker.worktree, path, text);
    }
}

async fn ask_for_review(f: &Fx) {
    let me = caller("s2", ToolRole::Worker);
    let asked = f.core.request_review(&me, None, "done").await;
    assert!(asked.is_ok(), "{asked:?}");
}

async fn first(core: &Core) -> ReviewItem {
    reviews(core)
        .await
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("no item"))
}

/// Waits until the first item is decided.
async fn decided(core: &Core, rx: &mut broadcast::Receiver<Event>) -> ReviewItem {
    loop {
        let item = first(core).await;
        if item.state != ReviewState::Open {
            return item;
        }
        if Core::next_event(rx).await.is_none() {
            panic!("core closed");
        }
    }
}

#[tokio::test]
async fn a_ready_task_is_kept_for_the_person_who_can_undo_it() {
    let f = fx(say()).await;
    set_auto_keep(&f.core, true).await;
    worker(&f, &[("b.rs", "new\n")]).await;
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;

    let item = decided(&f.core, &mut rx).await;
    assert_eq!(item.state, ReviewState::Approved);
    assert!(item.auto_kept && item.can_undo_keep, "{item:?}");
    assert_eq!(
        f.wt.files(ROOT).get("b.rs").map(String::as_str),
        Some("new\n")
    );
    assert!(f.wt.committed.lock().map(|c| c.is_empty()).unwrap_or(false));
    assert_eq!(
        audited(&f).last().map(|(_, e)| e.clone()),
        Some(AuditEvent::ReviewDecided {
            review: ReviewId("r1".into()),
            action: ReviewAction::AutoKept,
            files: vec!["b.rs".into()],
            more_files: 0,
            note: None,
        })
    );
    let told = transcript(&f.core, "s1").await.into_iter().any(|m| {
        matches!(m, AgentMessage::UserText { text, .. } if text.starts_with("Ovra: Worker w had its work kept by Ovra"))
    });
    assert!(told, "the coordinator hears who kept it");

    // Undone, it waits for the person's own decision from then on.
    ok(
        &f.core,
        json!({"method": "review.undo_keep", "params": {"id": "r1"}}),
    )
    .await;
    assert_eq!(f.wt.files(ROOT).get("b.rs"), None);
    auto_keep::run(&f.core, &sid("s2")).await;
    let item = first(&f.core).await;
    assert_eq!((item.state, item.auto_kept), (ReviewState::Open, false));
}

#[tokio::test]
async fn with_review_each_task_the_changes_wait() {
    let f = fx(say()).await;
    worker(&f, &[("b.rs", "new\n")]).await;
    ask_for_review(&f).await;
    auto_keep::run(&f.core, &sid("s2")).await;
    assert_eq!(first(&f.core).await.state, ReviewState::Open);
    assert_eq!(f.wt.files(ROOT).get("b.rs"), None);
    let on = ok(&f.core, json!({"method": "review.auto_keep"})).await;
    assert_eq!(on, Response::Review(ReviewResponse::AutoKeep { on: false }));

    // Turned on, what already waits is kept.
    let mut rx = f.core.subscribe();
    set_auto_keep(&f.core, true).await;
    assert_eq!(decided(&f.core, &mut rx).await.state, ReviewState::Approved);
}

#[tokio::test]
async fn what_needs_the_persons_eyes_waits_for_them() {
    // A protected file; a file the person changed too; a weakened test.
    let cases: [&[(&str, &str)]; 3] = [
        &[("b.rs", "new\n"), (".claude/settings.json", "{}\n")],
        &[("a.rs", "two\n")],
        &[("tests/a_test.rs", "#[ignore]\n#[test]\nfn a() {}\n")],
    ];
    for files in cases {
        let f = fx(say()).await;
        set_auto_keep(&f.core, true).await;
        worker(&f, files).await;
        // The person's own edit since the task started.
        f.wt.put(ROOT, "a.rs", "mine\n");
        ask_for_review(&f).await;
        auto_keep::run(&f.core, &sid("s2")).await;
        assert_eq!(first(&f.core).await.state, ReviewState::Open, "{files:?}");
    }
}

#[tokio::test]
async fn changes_the_person_asked_for_wait_for_them() {
    let f = fx(say()).await;
    worker(&f, &[("b.rs", "new\n")]).await;
    ask_for_review(&f).await;
    ok(
        &f.core,
        json!({"method": "review.comment", "params": {"id": "r1", "text": "rename it"}}),
    )
    .await;
    set_auto_keep(&f.core, true).await;
    auto_keep::run(&f.core, &sid("s2")).await;
    assert_eq!(first(&f.core).await.state, ReviewState::Open);
}

#[tokio::test]
async fn a_part_whose_files_merge_cleanly_with_the_project_is_kept() {
    let f = fx(say()).await;
    set_auto_keep(&f.core, true).await;
    worker(&f, &[("b.rs", "same\n")]).await;
    // Another part's keep wrote the same file meanwhile.
    f.wt.put(ROOT, "b.rs", "same\n");
    auto_keep::run(&f.core, &sid("s2")).await;
    assert_eq!(
        first(&f.core).await.state,
        ReviewState::Open,
        "not asked yet"
    );
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;
    assert_eq!(decided(&f.core, &mut rx).await.state, ReviewState::Approved);
}
