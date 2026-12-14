//! What task copies take on disk, and Clean up of the tasks that stopped on
//! their own (`docs/specs/worktree-setup.md`, "Disk use").

use super::*;
use crate::fakes::wait;
use crate::protocol::orchestration::{Copies, KeptWhy, Worker};

async fn copies(core: &Core, method: &str) -> Copies {
    match ok(core, json!({"method": method, "params": {"project": "p1"}})).await {
        Response::Orchestration(OrchestrationResponse::Copies(copies)) => copies,
        other => panic!("unexpected {other:?}"),
    }
}

/// A solo task whose agent changed `a.rs`, idle.
async fn solo_task(f: &Fx) -> Worker {
    let mut rx = f.core.subscribe();
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "fix it", "agent": "claude", "solo": true}});
    let Response::Orchestration(OrchestrationResponse::Task(task)) = ok(&f.core, start).await
    else {
        panic!("no task");
    };
    let worker = task.workers[0].clone();
    until(&mut rx, &worker.session.0, AgentStatus::Idle).await;
    f.wt.put(&worker.worktree, "a.rs", "one\ntwo\n");
    worker
}

/// The agent stopped with Ovra, not because the person stopped it.
fn stopped_on_its_own(core: &Core, session: &SessionId) {
    AgentHost::new(
        session.clone(),
        ProjectId("p1".into()),
        core.inner_sessions(),
        core.sink(),
    )
    .status(AgentStatus::Stopped);
}

fn removed(f: &Fx) -> Vec<PathBuf> {
    let removed = f.wt.removed.lock().map(|r| r.clone()).unwrap_or_default();
    removed.into_iter().map(|(dir, _)| dir).collect()
}

#[tokio::test]
async fn clean_up_removes_the_copy_of_a_decided_task_that_stopped_on_its_own() {
    let f = fx(say()).await;
    let worker = solo_task(&f).await;
    let items = reviews(&f.core).await;
    ok(
        &f.core,
        approval(&f.core, &items[0].id.0, json!(null)).await,
    )
    .await;
    stopped_on_its_own(&f.core, &worker.session);

    let before = copies(&f.core, "orchestration.copies").await;
    assert_eq!(before.stopped, 1);
    assert!(
        before.disk.is_some_and(|d| d.bytes > 0 && d.complete),
        "{before:?}"
    );
    // Only the person's stop ends a task: on its own the copy stays.
    assert!(removed(&f).is_empty());

    let after = copies(&f.core, "orchestration.clean_up").await;
    assert_eq!(removed(&f), vec![PathBuf::from(&worker.worktree)]);
    assert_eq!(after.stopped, 0);
    assert_eq!(after.disk.map(|d| d.bytes), Some(0));
}

#[tokio::test]
async fn clean_up_keeps_a_copy_whose_work_waits_and_a_task_that_runs() {
    let f = fx(say()).await;
    let waits = solo_task(&f).await;
    stopped_on_its_own(&f.core, &waits.session);
    // Idle, not stopped: it may go on.
    let _runs = solo_task(&f).await;

    let after = copies(&f.core, "orchestration.clean_up").await;
    assert!(removed(&f).is_empty());
    assert_eq!(after.stopped, 1, "the stopped one still has its copy");
    // Each kept copy says why, by the rule that kept it.
    let why: Vec<(String, KeptWhy)> = after
        .kept
        .iter()
        .map(|k| (k.task.0.clone(), k.why.clone()))
        .collect();
    assert_eq!(
        why,
        [
            ("t1".to_owned(), KeptWhy::Changes),
            ("t2".to_owned(), KeptWhy::Working)
        ]
    );
    // Only Clean up says why; the count every minute does not.
    assert!(
        copies(&f.core, "orchestration.copies")
            .await
            .kept
            .is_empty()
    );
    // Its build output goes all the same; the running task keeps its own.
    assert_eq!(dropped(&f), vec![PathBuf::from(&waits.worktree)]);
}

fn dropped(f: &Fx) -> Vec<PathBuf> {
    f.wt.dropped_built
        .lock()
        .map(|d| d.clone())
        .unwrap_or_default()
}

#[tokio::test]
async fn build_output_goes_once_the_work_is_kept_and_not_while_it_waits() {
    let f = fx(say()).await;
    let worker = solo_task(&f).await;
    let items = reviews(&f.core).await;
    wait::settle().await;
    assert!(dropped(&f).is_empty(), "nothing decided yet");
    ok(
        &f.core,
        approval(&f.core, &items[0].id.0, json!(null)).await,
    )
    .await;
    wait::settle().await;
    assert_eq!(dropped(&f), vec![PathBuf::from(&worker.worktree)]);
}

#[tokio::test]
async fn a_new_copy_goes_into_the_project_and_its_leftovers_are_found_there() {
    let f = fx(say()).await;
    if let Ok(mut inside) = f.wt.copies_in_project.lock() {
        *inside = true;
    }
    let worker = solo_task(&f).await;
    let copies = PathBuf::from(ROOT).join(".ovra-copies");
    assert_eq!(
        PathBuf::from(&worker.worktree),
        copies.join("t1").join("agent")
    );
    let leftovers = json!({"method": "orchestration.leftovers", "params": {"project": "p1"}});
    let Response::Orchestration(OrchestrationResponse::Leftovers(left)) =
        ok(&f.core, leftovers).await
    else {
        panic!("no leftovers");
    };
    assert_eq!(left, Vec::new(), "the task's own copy is no leftover");
}

#[tokio::test]
async fn a_session_in_the_project_folder_starts_with_the_copies_folder_made() {
    let f = fx(say()).await;
    let asked = || {
        f.wt.copies_dirs_asked
            .lock()
            .map(|a| a.clone())
            .unwrap_or_default()
    };
    let mut rx = f.core.subscribe();
    let start = json!({"method": "agents.start", "params": {
        "project": "p1", "agent": "claude", "mode": "direct", "prompt": "go"}});
    let Response::Agents(crate::protocol::agents::AgentsResponse::Session(info)) =
        ok(&f.core, start).await
    else {
        panic!("not started");
    };
    until(&mut rx, &info.id.0, AgentStatus::Idle).await;
    // Made before its sandbox: Linux and Windows protect only what exists.
    // Before its baseline and again before its sandbox: both the root.
    let asked_first = asked();
    assert!(!asked_first.is_empty(), "never asked");
    assert!(
        asked_first.iter().all(|p| p.as_os_str() == ROOT),
        "{asked_first:?}"
    );
    // A worker's session works in its copy: only its task asks, for the
    // project's root, never for the copy.
    let worker = solo_task(&f).await;
    assert!(
        !asked().contains(&PathBuf::from(&worker.worktree)),
        "{:?}",
        asked()
    );
}

#[tokio::test]
async fn the_git_history_every_copy_shares_counts_apart_once_there_are_copies() {
    let f = fx(say()).await;
    let objects = PathBuf::from(ROOT).join(".git").join("objects");
    f.wt.put(&objects, "pack/one.pack", &"x".repeat(5000));
    assert_eq!(copies(&f.core, "orchestration.copies").await.history, None);

    let _worker = solo_task(&f).await;
    let now = copies(&f.core, "orchestration.copies").await;
    assert_eq!(
        now.history.map(|h| (h.bytes, h.complete)),
        Some((5000, true))
    );
}

#[tokio::test]
async fn an_agents_clean_up_removes_a_stopped_copy_whose_work_is_in_the_project() {
    let f = fx(say()).await;
    // Never decided in review, but the project's folder has the very file.
    let same = solo_task(&f).await;
    f.wt.put(ROOT, "a.rs", "one\ntwo\n");
    stopped_on_its_own(&f.core, &same.session);
    // Its work is nowhere else: it stays.
    let other = solo_task(&f).await;
    f.wt.put(&other.worktree, "b.rs", "only here\n");
    stopped_on_its_own(&f.core, &other.session);
    // And a task that may go on keeps its copy whatever is in it.
    let runs = solo_task(&f).await;

    // The person's own Clean up leaves an undecided copy.
    copies(&f.core, "orchestration.clean_up").await;
    assert!(removed(&f).is_empty());

    // Below Auto the person cleans up.
    let asker = caller(&runs.session.0, ToolRole::Worker);
    let low = json!({"method": "agents.set_access", "params": {
        "session": runs.session.0, "level": "ask_first", "run_waiting": []}});
    ok(&f.core, low).await;
    let refused = f.core.clean_up_copies(&asker).await;
    assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    assert!(removed(&f).is_empty());
    let auto = json!({"method": "agents.set_access", "params": {
        "session": runs.session.0, "level": "auto", "run_waiting": []}});
    ok(&f.core, auto).await;
    let done = f.core.clean_up_copies(&asker).await;
    let done = done.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(removed(&f), vec![PathBuf::from(&same.worktree)]);
    assert_eq!((done.removed, done.left), (1, 2));
    // Its item no longer shows anything to decide.
    let items = reviews(&f.core).await;
    let item = items.iter().find(|i| i.session == same.session);
    assert!(item.is_none());
}

/// A partly kept item's other files live only in the copy: new work that
/// is in the project too does not let an agent's clean up take it.
#[tokio::test]
async fn an_agents_clean_up_leaves_a_copy_a_partly_kept_item_still_needs() {
    let f = fx(say()).await;
    let part = solo_task(&f).await;
    f.wt.put(&part.worktree, ".envrc", "export X=1\n");
    let items = reviews(&f.core).await;
    let item = items.iter().rev().find(|i| i.session == part.session);
    let id = item.map(|i| i.id.0.clone()).unwrap_or_default();
    // Kept without its protected file: that one still waits in its copy.
    ok(&f.core, approval(&f.core, &id, json!(null)).await).await;
    f.wt.put(&part.worktree, "c.rs", "more\n");
    f.wt.put(ROOT, "c.rs", "more\n");
    let _ = reviews(&f.core).await;
    stopped_on_its_own(&f.core, &part.session);
    let runs = solo_task(&f).await;
    let auto = json!({"method": "agents.set_access", "params": {
        "session": runs.session.0, "level": "auto", "run_waiting": []}});
    ok(&f.core, auto).await;
    let asker = caller(&runs.session.0, ToolRole::Worker);
    let done = f.core.clean_up_copies(&asker).await;
    assert_eq!(done.map(|d| d.removed).ok(), Some(0));
    assert!(removed(&f).is_empty());
}

// Every copy goes once nothing in it waits for the person, without anyone
// opening its project (no `orchestration.list`, no Clean up): what only
// time settles is found by the hourly `tidy`.

fn now() -> u64 {
    crate::agents::now_ms()
}

#[tokio::test]
async fn a_task_that_stopped_by_itself_and_was_left_alone_ends_and_its_copy_goes() {
    let f = fx(say()).await;
    let worker = solo_task(&f).await;
    let items = reviews(&f.core).await;
    ok(
        &f.core,
        approval(&f.core, &items[0].id.0, json!(null)).await,
    )
    .await;
    stopped_on_its_own(&f.core, &worker.session);

    // The person may still press Continue: the copy stays.
    crate::orchestration::tasks::tidy(&f.core, now()).await;
    assert!(removed(&f).is_empty());

    crate::orchestration::tasks::tidy(&f.core, now() + crate::orchestration::tasks::LEFT_ALONE_MS)
        .await;
    assert_eq!(removed(&f), vec![PathBuf::from(&worker.worktree)]);
}

#[tokio::test]
async fn a_left_alone_task_keeps_a_copy_whose_work_waits() {
    let f = fx(say()).await;
    let worker = solo_task(&f).await;
    stopped_on_its_own(&f.core, &worker.session);

    crate::orchestration::tasks::tidy(&f.core, now() + crate::orchestration::tasks::LEFT_ALONE_MS)
        .await;
    assert!(removed(&f).is_empty(), "nobody decided on its change");
}

#[tokio::test]
async fn a_discarded_copy_goes_once_its_undo_ran_out_without_opening_the_project() {
    let f = fx(say()).await;
    let worker = solo_task(&f).await;
    let items = reviews(&f.core).await;
    let reject = json!({"method": "review.reject", "params": {"id": items[0].id.0}});
    ok(&f.core, reject).await;
    stopped_on_its_own(&f.core, &worker.session);
    crate::orchestration::tasks::tidy(&f.core, now() + crate::orchestration::tasks::LEFT_ALONE_MS)
        .await;
    assert!(removed(&f).is_empty(), "a discard can be undone for a day");

    crate::orchestration::review::age_discards(&f.core);
    crate::orchestration::tasks::tidy(&f.core, now() + crate::orchestration::tasks::LEFT_ALONE_MS)
        .await;
    assert_eq!(removed(&f), vec![PathBuf::from(&worker.worktree)]);
}

#[tokio::test]
async fn a_copy_that_is_gone_from_disk_leaves_no_record() {
    let f = fx(say()).await;
    let worker = solo_task(&f).await;
    let stop = json!({"method": "orchestration.stop", "params": {"task": "t1"}});
    ok(&f.core, stop).await;
    wait::settle().await;
    let list = json!({"method": "orchestration.list", "params": {"project": "p1"}});
    ok(&f.core, list.clone()).await;
    assert!(removed(&f).is_empty(), "its change waits for the person");

    // Someone removed the folder by hand: nothing in it can wait any more.
    f.wt.vanish(&worker.worktree);
    ok(&f.core, list).await;
    assert_eq!(removed(&f), vec![PathBuf::from(&worker.worktree)]);
    let after = copies(&f.core, "orchestration.copies").await;
    assert_eq!(after.stopped, 0, "{after:?}");
}

// Removing a project takes its sessions and tasks with it: its copies go
// first, or the removal waits, never leaving one without a record.

fn remove_project() -> serde_json::Value {
    json!({"method": "projects.remove", "params": {"id": "p1"}})
}

fn listed(core: &Core) -> bool {
    core.project_store().get(&ProjectId("p1".into())).is_ok()
}

#[tokio::test]
async fn removing_a_project_removes_its_settled_copies_first() {
    let f = fx(say()).await;
    let discarded = solo_task(&f).await;
    let items = reviews(&f.core).await;
    let reject = json!({"method": "review.reject", "params": {"id": items[0].id.0}});
    ok(&f.core, reject).await;
    stopped_on_its_own(&f.core, &discarded.session);
    let kept = solo_task(&f).await;
    let items = reviews(&f.core).await;
    let item = items.iter().find(|i| i.session == kept.session);
    let id = item.map(|i| i.id.0.clone()).unwrap_or_default();
    ok(&f.core, approval(&f.core, &id, json!(null)).await).await;
    stopped_on_its_own(&f.core, &kept.session);

    ok(&f.core, remove_project()).await;
    let mut gone = removed(&f);
    gone.sort();
    let mut want = vec![
        PathBuf::from(&kept.worktree),
        PathBuf::from(&discarded.worktree),
    ];
    want.sort();
    assert_eq!(gone, want, "a discard's Undo ends with its project");
    assert!(!listed(&f.core));
}

#[tokio::test]
async fn removing_a_project_waits_while_a_copy_holds_undecided_work_or_runs() {
    let f = fx(say()).await;
    let waits = solo_task(&f).await;
    stopped_on_its_own(&f.core, &waits.session);
    let refused = call(&f.core, remove_project()).await;
    assert_eq!(code(refused), ErrorCode::Conflict);
    assert!(listed(&f.core) && removed(&f).is_empty());

    let _runs = solo_task(&f).await;
    let refused = call(&f.core, remove_project()).await;
    assert_eq!(code(refused), ErrorCode::Conflict);
    assert!(listed(&f.core) && removed(&f).is_empty());
}

#[tokio::test]
async fn a_copy_ovra_cleaned_up_waits_for_nothing() {
    // Its item stays open, but Reviews shows nothing of it: the task's
    // state, the Coordinator and schedules must not say it waits, by the
    // same rule as Reviews (review_wait).
    let f = fx(say()).await;
    let worker = solo_task(&f).await;
    // Its agent took its change back: nothing in the copy to lose.
    f.wt.put(&worker.worktree, "a.rs", "one\n");
    stopped_on_its_own(&f.core, &worker.session);
    copies(&f.core, "orchestration.clean_up").await;
    assert_eq!(removed(&f), vec![PathBuf::from(&worker.worktree)]);
    assert!(!crate::orchestration::waits_for_review(&f.core, &worker.session).await);
}

// What an over task leaves behind waits for nobody: no question of it asks
// the person, no review of a copy that is gone waits for a Keep that could
// only fail on the missing folder.

/// The item of `worker`'s change, while it is listed.
async fn item_of(core: &Core, worker: &Worker) -> ReviewItem {
    let items = reviews(core).await;
    let item = items.into_iter().find(|i| i.session == worker.session);
    item.unwrap_or_else(|| panic!("no item"))
}

/// Whether the item `id` is gone: a Keep of it (a window that still shows
/// it) finds nothing, rather than failing on its copy's folder.
async fn decided(core: &Core, id: &str) -> bool {
    let keep = json!({"method": "review.approve", "params": {"id": id, "commit": null}});
    call(core, keep)
        .await
        .is_err_and(|e| e.code == ErrorCode::NotFound)
}

#[tokio::test]
async fn a_left_alone_task_s_question_to_the_person_is_withdrawn() {
    use crate::protocol::board::{Author, Choices, EntryBody};
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let send = json!({"method": "coordinator.send", "params": {"project": "p1", "text": "Measure the export"}});
    ok(&f.core, send).await;
    until(&mut rx, "s1", AgentStatus::Idle).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let choices = Choices {
        done: Some("Signed in".into()),
        ..Choices::default()
    };
    let asked = f
        .core
        .board_ask_choosing(&boss, "person", "Sign in to Claude again", choices)
        .unwrap_or_else(|e| panic!("{e}"));
    // Its lead failed on its own: nobody stopped the task.
    stopped_on_its_own(&f.core, &sid("s1"));

    // The person may still answer and go on for a day.
    crate::orchestration::tasks::tidy(&f.core, now()).await;
    assert_eq!(f.core.questions_for_person().len(), 1);

    crate::orchestration::tasks::tidy(&f.core, now() + crate::orchestration::tasks::LEFT_ALONE_MS)
        .await;
    assert!(f.core.questions_for_person().is_empty());
    let (all, _) = f
        .core
        .board_read(&boss, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(all.iter().any(|e| matches!(&e.body,
        EntryBody::Answer { question, text, .. } if question == &asked.0.id && text.starts_with("Withdrawn:"))
        && e.author == Author::Ovra));
}

#[tokio::test]
async fn a_removed_copy_takes_its_open_review_with_it() {
    let f = fx(say()).await;
    let worker = solo_task(&f).await;
    let item = item_of(&f.core, &worker).await;
    // Its change went away again: nothing in the copy waits for a decision.
    f.wt.put(&worker.worktree, "a.rs", "one\n");
    stopped_on_its_own(&f.core, &worker.session);

    crate::orchestration::tasks::tidy(&f.core, now() + crate::orchestration::tasks::LEFT_ALONE_MS)
        .await;
    assert_eq!(removed(&f), vec![PathBuf::from(&worker.worktree)]);
    // Nothing waits for Keep: it is not listed, and a Keep of it finds
    // nothing instead of failing on the folder.
    assert!(
        reviews(&f.core)
            .await
            .iter()
            .all(|i| i.session != worker.session)
    );
    assert!(decided(&f.core, &item.id.0).await);
}

#[tokio::test]
async fn an_open_review_of_a_copy_removed_before_is_closed() {
    let f = fx(say()).await;
    let worker = solo_task(&f).await;
    let item = item_of(&f.core, &worker).await;
    f.wt.put(&worker.worktree, "a.rs", "one\n");
    stopped_on_its_own(&f.core, &worker.session);
    // An Ovra before this one removed the copy and left its item open.
    crate::orchestration::tasks::mark_cleaned(&f.core, &worker.session);
    f.wt.vanish(&worker.worktree);

    crate::orchestration::tasks::tidy(&f.core, now() + crate::orchestration::tasks::LEFT_ALONE_MS)
        .await;
    assert!(
        reviews(&f.core)
            .await
            .iter()
            .all(|i| i.session != worker.session)
    );
    assert!(decided(&f.core, &item.id.0).await);
}

#[tokio::test]
async fn a_cleaned_copy_still_on_disk_keeps_its_open_review() {
    let f = fx(say()).await;
    let worker = solo_task(&f).await;
    let item = item_of(&f.core, &worker).await;
    stopped_on_its_own(&f.core, &worker.session);
    // Marked while its removal runs: the folder and its change are still there.
    crate::orchestration::tasks::mark_cleaned(&f.core, &worker.session);

    crate::orchestration::tasks::tidy(&f.core, now() + crate::orchestration::tasks::LEFT_ALONE_MS)
        .await;
    assert!(removed(&f).is_empty());
    // Only a folder that is gone closes its item: it is still there.
    assert!(!decided(&f.core, &item.id.0).await);
}
