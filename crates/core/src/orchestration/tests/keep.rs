//! `review.undo_keep`: a keep without a commit can be taken back.

use super::*;
use crate::services::Worktrees;

async fn undo_keep(core: &Core, id: &str) -> (ReviewItem, Vec<String>, Vec<String>) {
    let done = ok(
        core,
        json!({"method": "review.undo_keep", "params": {"id": id}}),
    )
    .await;
    let Response::Review(ReviewResponse::Done {
        item,
        conflicts,
        restored,
    }) = done
    else {
        panic!("unexpected {done:?}");
    };
    (*item, conflicts, restored)
}

fn item_of(items: &[ReviewItem], id: &str) -> ReviewItem {
    items
        .iter()
        .find(|i| i.id.0 == id)
        .cloned()
        .unwrap_or_else(|| panic!("no item {id}"))
}

/// A task with one idle worker that changed `files` in its worktree.
async fn worker_with(f: &Fx, name: &str, session: &str, files: &[(&str, &str)]) -> String {
    let mut rx = f.core.subscribe();
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, name, "x", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, session, AgentStatus::Idle).await;
    for (path, text) in files {
        f.wt.put(&worker.worktree, path, text);
    }
    worker.worktree
}

#[tokio::test]
async fn a_kept_workers_copy_can_be_taken_back_and_the_review_opens_again() {
    let f = fx(say()).await;
    start_task(&f.core, 3).await;
    f.wt.put(ROOT, "a.rs", "mine\n");
    worker_with(&f, "w", "s2", &[("a.rs", "worker\n"), ("b.rs", "new\n")]).await;
    ok(&f.core, approval(&f.core, "r1", json!(null)).await).await;
    let kept = item_of(&reviews(&f.core).await, "r1");
    assert_eq!(kept.state, ReviewState::Approved);
    assert!(kept.can_undo_keep);
    assert_eq!(
        f.wt.files(ROOT).get("b.rs").map(String::as_str),
        Some("new\n")
    );

    let (item, conflicts, mut restored) = undo_keep(&f.core, "r1").await;
    restored.sort();
    assert_eq!(item.state, ReviewState::Open);
    assert!(!item.can_undo_keep);
    assert!(conflicts.is_empty());
    assert_eq!(restored, ["a.rs", "b.rs"]);
    assert_eq!(
        f.wt.files(ROOT).get("a.rs").map(String::as_str),
        Some("mine\n")
    );
    assert_eq!(f.wt.files(ROOT).get("b.rs"), None);
    let mut paths: Vec<String> = item.files.iter().map(|c| c.path.clone()).collect();
    paths.sort();
    assert_eq!(paths, ["a.rs", "b.rs"], "the same changes wait again");
    assert_eq!(
        audited(&f).last().map(|(_, e)| e.clone()),
        Some(AuditEvent::ReviewDecided {
            review: ReviewId("r1".into()),
            action: ReviewAction::UndoneKeep,
            files: vec!["a.rs".into(), "b.rs".into()],
            more_files: 0,
            note: None,
        })
    );
    let twice = call(
        &f.core,
        json!({"method": "review.undo_keep", "params": {"id": "r1"}}),
    )
    .await;
    assert_eq!(code(twice), ErrorCode::Conflict);
    // And it can be kept again.
    ok(&f.core, approval(&f.core, "r1", json!(null)).await).await;
    assert_eq!(
        f.wt.files(ROOT).get("b.rs").map(String::as_str),
        Some("new\n")
    );
}

#[tokio::test]
async fn undoing_a_keep_leaves_what_the_person_changed_since() {
    let f = fx(say()).await;
    start_task(&f.core, 3).await;
    worker_with(&f, "w", "s2", &[("b.rs", "new\n"), ("c.rs", "also\n")]).await;
    ok(&f.core, approval(&f.core, "r1", json!(null)).await).await;
    f.wt.put(ROOT, "c.rs", "edited by me\n");
    let (_, conflicts, restored) = undo_keep(&f.core, "r1").await;
    assert_eq!(
        (conflicts, restored),
        (vec!["c.rs".to_owned()], vec!["b.rs".to_owned()])
    );
    assert_eq!(
        f.wt.files(ROOT).get("c.rs").map(String::as_str),
        Some("edited by me\n")
    );
}

#[tokio::test]
async fn other_decisions_leave_the_undo_of_a_keep_but_a_commit_is_not_undone() {
    let f = fx(say()).await;
    start_task(&f.core, 3).await;
    worker_with(&f, "one", "s2", &[("b.rs", "one\n")]).await;
    worker_with(&f, "two", "s3", &[("c.rs", "two\n")]).await;
    worker_with(&f, "three", "s4", &[("d.rs", "three\n")]).await;
    ok(&f.core, approval(&f.core, "r1", json!(null)).await).await;
    ok(&f.core, approval(&f.core, "r2", json!("Add c")).await).await;
    ok(
        &f.core,
        json!({"method": "review.reject", "params": {"id": "r3"}}),
    )
    .await;
    let items = reviews(&f.core).await;
    assert!(item_of(&items, "r1").can_undo_keep, "lives until a commit");
    assert!(
        !item_of(&items, "r2").can_undo_keep,
        "a commit is not undone"
    );
    let undo = call(
        &f.core,
        json!({"method": "review.undo_keep", "params": {"id": "r2"}}),
    )
    .await;
    assert_eq!(code(undo), ErrorCode::Conflict);
    let (item, _, restored) = undo_keep(&f.core, "r1").await;
    assert_eq!(
        (item.state, restored),
        (ReviewState::Open, vec!["b.rs".to_owned()])
    );
}

#[tokio::test]
async fn a_commit_that_takes_in_a_kept_file_ends_the_undo_of_its_keep() {
    let git = Arc::new(crate::fakes::MemoryGit::repo());
    let f = fx_with_git(say(), Some(git.clone())).await;
    let set_head = |head: String| {
        if let Some(status) = git
            .status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_mut()
        {
            status.head = Some(head);
        }
    };
    let snapshot = || f.wt.snapshot(PathBuf::from(ROOT));
    set_head(snapshot().await.unwrap_or_else(|e| panic!("{e}")));
    start_task(&f.core, 3).await;
    worker_with(&f, "w", "s2", &[("b.rs", "new\n")]).await;
    ok(&f.core, approval(&f.core, "r1", json!(null)).await).await;
    // A commit of another file leaves it: HEAD then holds other.rs, not b.rs.
    f.wt.delete(ROOT, "b.rs");
    f.wt.put(ROOT, "other.rs", "mine\n");
    let unrelated = snapshot().await.unwrap_or_else(|e| panic!("{e}"));
    f.wt.delete(ROOT, "other.rs");
    f.wt.put(ROOT, "b.rs", "new\n");
    set_head(unrelated);
    assert!(item_of(&reviews(&f.core).await, "r1").can_undo_keep);
    // One that took b.rs in ends it.
    set_head(snapshot().await.unwrap_or_else(|e| panic!("{e}")));
    assert!(!item_of(&reviews(&f.core).await, "r1").can_undo_keep);
    let undo = call(
        &f.core,
        json!({"method": "review.undo_keep", "params": {"id": "r1"}}),
    )
    .await;
    assert_eq!(code(undo), ErrorCode::Conflict);
}

#[tokio::test]
async fn the_workers_new_work_ends_the_undo_of_its_keep() {
    let f = fx(say()).await;
    start_task(&f.core, 3).await;
    let tree = worker_with(&f, "w", "s2", &[("b.rs", "one\n")]).await;
    ok(&f.core, approval(&f.core, "r1", json!(null)).await).await;
    f.wt.put(&tree, "b.rs", "two\n");
    let undo = call(
        &f.core,
        json!({"method": "review.undo_keep", "params": {"id": "r1"}}),
    )
    .await;
    assert_eq!(code(undo), ErrorCode::Conflict);
    // Listing opens the new work as its own item, which ends the undo.
    let items = reviews(&f.core).await;
    assert!(!item_of(&items, "r1").can_undo_keep);
    assert_eq!(item_of(&items, "r2").state, ReviewState::Open);
}

#[tokio::test]
async fn the_workers_new_work_ends_the_undo_of_its_discard() {
    let f = fx(say()).await;
    start_task(&f.core, 3).await;
    let tree = worker_with(&f, "w", "s2", &[("b.rs", "one\n")]).await;
    let reject = json!({"method": "review.reject", "params": {"id": "r1"}});
    ok(&f.core, reject).await;
    f.wt.put(&tree, "c.rs", "two\n");
    let undo = json!({"method": "review.undo_reject", "params": {"id": "r1"}});
    assert_eq!(code(call(&f.core, undo.clone()).await), ErrorCode::Conflict);
    assert_eq!(f.wt.files(&tree).get("b.rs"), None, "the new work stays");
    // Listing opens the new work as its own item, which ends the undo.
    let items = reviews(&f.core).await;
    assert!(!item_of(&items, "r1").can_undo);
    assert_eq!(item_of(&items, "r2").state, ReviewState::Open);
    f.wt.delete(&tree, "c.rs");
    assert_eq!(code(call(&f.core, undo).await), ErrorCode::Conflict);
}

#[tokio::test]
async fn an_ended_task_takes_its_folder_and_branch_along() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    start_task(&f.core, 3).await;
    let tree = worker_with(&f, "w", "s2", &[("b.rs", "new\n")]).await;
    ok(&f.core, approval(&f.core, "r1", json!(null)).await).await;
    ok(
        &f.core,
        json!({"method": "orchestration.stop", "params": {"task": "t1"}}),
    )
    .await;
    until(&mut rx, "s1", AgentStatus::Stopped).await;
    let list = json!({"method": "orchestration.list", "params": {"project": "p1"}});
    ok(&f.core, list).await;
    assert!(!f.wt.has(&tree), "the keep's undo does not hold the folder");
    let deleted =
        f.wt.deleted_branches
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
    assert_eq!(deleted.len(), 1, "its branch goes with it");
    // The keep can still be undone: the files go, the item counts as discarded.
    assert!(item_of(&reviews(&f.core).await, "r1").can_undo_keep);
    let (item, _, restored) = undo_keep(&f.core, "r1").await;
    assert_eq!(
        (item.state, restored),
        (ReviewState::Rejected, vec!["b.rs".to_owned()])
    );
    assert_eq!(f.wt.files(ROOT).get("b.rs"), None);
}

#[tokio::test]
async fn once_the_workers_folder_is_gone_an_undone_keep_counts_as_discarded() {
    let f = fx(say()).await;
    start_task(&f.core, 3).await;
    let tree = worker_with(&f, "w", "s2", &[("b.rs", "new\n")]).await;
    ok(&f.core, approval(&f.core, "r1", json!(null)).await).await;
    // An older Ovra removed it right after the keep.
    crate::orchestration::tasks::mark_cleaned(&f.core, &sid("s2"));
    let removed =
        f.wt.remove(PathBuf::from(ROOT), PathBuf::from(&tree), Vec::new())
            .await;
    assert!(removed.is_ok(), "{removed:?}");
    let (item, _, restored) = undo_keep(&f.core, "r1").await;
    assert_eq!(item.state, ReviewState::Rejected);
    assert_eq!(restored, ["b.rs"]);
    assert_eq!(f.wt.files(ROOT).get("b.rs"), None);
}

#[tokio::test]
async fn a_kept_direct_review_opens_again_and_can_then_be_discarded() {
    let f = DirectFx::start().await;
    f.direct_writes("a.rs", "agent\n").await;
    let item = idle_direct_item(&f).await;
    let id = item.id.0.clone();
    ok(
        &f.core,
        json!({"method": "review.approve", "params": {"id": id, "commit": null}}),
    )
    .await;
    let kept = item_of(&reviews(&f.core).await, &id);
    assert_eq!(kept.state, ReviewState::Approved);
    assert!(kept.can_undo_keep);

    let (item, conflicts, restored) = undo_keep(&f.core, &id).await;
    assert!(
        conflicts.is_empty() && restored.is_empty(),
        "nothing on disk changes"
    );
    assert_eq!(item.state, ReviewState::Open);
    assert_eq!(
        item.files
            .iter()
            .map(|c| c.path.as_str())
            .collect::<Vec<_>>(),
        ["a.rs"]
    );
    // The agent's attribution came back: a discard reverts its file.
    ok(
        &f.core,
        json!({"method": "review.reject", "params": {"id": id}}),
    )
    .await;
    assert_eq!(
        f.wt.files(ROOT).get("a.rs").map(String::as_str),
        Some("one\n")
    );
}

#[tokio::test]
async fn a_direct_keep_is_not_undone_once_the_agent_changed_files_again() {
    let f = DirectFx::start().await;
    f.direct_writes("a.rs", "agent\n").await;
    let id = idle_direct_item(&f).await.id.0;
    ok(
        &f.core,
        json!({"method": "review.approve", "params": {"id": id, "commit": "Keep it"}}),
    )
    .await;
    assert!(
        !item_of(&reviews(&f.core).await, &id).can_undo_keep,
        "committed"
    );
    let item = item_of(&reviews(&f.core).await, &id);
    let committed = f.wt.committed.lock().map(|c| c.clone()).unwrap_or_default();
    assert_eq!(
        committed.last().map(|c| c.2.clone()),
        Some(format!("Keep it\n\nOvra-Task: {}", item.session.0)),
        "a direct session is its own task"
    );
    f.direct_writes("a.rs", "more\n").await;
    let next = idle_direct_item(&f).await.id.0;
    ok(
        &f.core,
        json!({"method": "review.approve", "params": {"id": next, "commit": null}}),
    )
    .await;
    f.direct_writes("a.rs", "again\n").await;
    let undo = call(
        &f.core,
        json!({"method": "review.undo_keep", "params": {"id": next}}),
    )
    .await;
    assert_eq!(code(undo), ErrorCode::Conflict);
}

#[tokio::test]
async fn after_keep_commit_commits_what_a_keep_takes_in() {
    let f = fx(say()).await;
    ok(
        &f.core,
        json!({"method": "team.set_more", "params": {"project": "p1",
            "more": {"after_keep": "commit"}}}),
    )
    .await;
    start_task(&f.core, 3).await;
    worker_with(&f, "w", "s2", &[("b.rs", "new\n")]).await;
    ok(&f.core, approval(&f.core, "r1", json!(null)).await).await;
    let committed = f.wt.committed.lock().map(|c| c.clone()).unwrap_or_default();
    assert_eq!(committed.len(), 1);
    assert_eq!(committed[0].1, ["b.rs"]);
    // The commit names the task (its coordinator's session) for blame.
    assert_eq!(committed[0].2, "Keep the agent's changes\n\nOvra-Task: s1");
    // A commit is not undone.
    assert!(!item_of(&reviews(&f.core).await, "r1").can_undo_keep);
}

/// Ovra's default lands on a pull request only where a forge can open
/// one: a build without the forge keeps the work in the folder, with the
/// reason on the task's board, and Keep never fails for it.
#[tokio::test]
async fn by_default_a_build_without_the_forge_keeps_in_the_folder() {
    let f = fx(say()).await;
    // The project names nothing: Ovra's default.
    ok(
        &f.core,
        json!({"method": "team.set_more", "params": {"project": "p1", "more": {}}}),
    )
    .await;
    let mut rx = f.core.subscribe();
    start_task(&f.core, 3).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, "w", "x", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, "s2", AgentStatus::Idle).await;
    f.wt.put(&worker.worktree, "b.rs", "new\n");
    let approve = approval(&f.core, "r1", json!(null)).await;
    ok(&f.core, approve).await;
    assert_eq!(
        f.wt.files(ROOT).get("b.rs").map(String::as_str),
        Some("new\n")
    );
    let board = ok(
        &f.core,
        json!({"method": "board.list", "params": {"task": "t1"}}),
    )
    .await;
    let said = format!("{board:?}");
    assert!(
        said.contains("Kept here: pull requests need the forge"),
        "{said}"
    );
}
