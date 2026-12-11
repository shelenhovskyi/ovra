//! The project moved on under a worker (`docs/specs/main-moved.md`).

use super::*;
use crate::protocol::review::Behind;

/// A task whose worker `s2` changed `a.rs` and `b.rs` and is idle; returns
/// its worktree.
async fn worker(f: &Fx, rx: &mut broadcast::Receiver<Event>) -> String {
    f.wt.put(ROOT, "b.rs", "b\n");
    start_task(&f.core, 3).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, "w", "x", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(rx, "s2", AgentStatus::Idle).await;
    f.wt.put(&worker.worktree, "a.rs", "one\nworker\n");
    f.wt.put(&worker.worktree, "b.rs", "worker b\n");
    worker.worktree
}

async fn update(f: &Fx, conflicts: bool) -> (ReviewItem, u32, Vec<String>, bool) {
    let done = ok(
        &f.core,
        json!({"method": "review.update", "params": {"id": "r1", "conflicts": conflicts}}),
    )
    .await;
    let Response::Review(ReviewResponse::Updated {
        item,
        files,
        conflicts,
        written,
    }) = done
    else {
        panic!("unexpected {done:?}");
    };
    (*item, files, conflicts, written)
}

#[tokio::test]
async fn the_inbox_learns_which_files_keep_would_leave_out() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    worker(&f, &mut rx).await;
    assert_eq!(reviews(&f.core).await[0].behind, None, "nothing moved yet");

    // The person edits a file of the worker's and one of their own.
    f.wt.put(ROOT, "b.rs", "mine\n");
    f.wt.put(ROOT, "c.rs", "new\n");
    let item = reviews(&f.core).await.remove(0);
    assert_eq!(
        item.behind,
        Some(Behind {
            files: 2,
            clashes: vec!["b.rs".to_owned()],
            merges: true,
        })
    );
}

#[tokio::test]
async fn an_update_brings_the_project_in_and_keep_then_copies_everything() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let dir = worker(&f, &mut rx).await;
    f.wt.put(ROOT, "c.rs", "new\n");

    let (item, files, conflicts, written) = update(&f, false).await;
    assert_eq!((files, conflicts.len(), written), (1, 0, true));
    assert_eq!(item.behind, None);
    let paths: Vec<&str> = item.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["a.rs", "b.rs"], "only the worker's own changes");
    assert_eq!(
        f.wt.files(&dir).get("c.rs").map(String::as_str),
        Some("new\n")
    );

    ok(&f.core, approval(&f.core, "r1", json!(null)).await).await;
    let main = f.wt.files(ROOT);
    assert_eq!(main.get("b.rs").map(String::as_str), Some("worker b\n"));
    assert_eq!(main.get("c.rs").map(String::as_str), Some("new\n"));
    assert_eq!(reviews(&f.core).await[0].state, ReviewState::Approved);
}

#[tokio::test]
async fn conflicts_are_written_only_when_the_person_asks_and_the_agent_hears_of_them() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let dir = worker(&f, &mut rx).await;
    f.wt.put(ROOT, "b.rs", "mine\n");

    let (item, files, conflicts, written) = update(&f, false).await;
    assert_eq!(
        (files, conflicts.clone(), written),
        (0, vec!["b.rs".to_owned()], false)
    );
    assert_eq!(
        f.wt.files(&dir).get("b.rs").map(String::as_str),
        Some("worker b\n")
    );
    assert!(item.behind.is_some(), "still behind");

    let (item, files, conflicts, written) = update(&f, true).await;
    assert_eq!(
        (files, conflicts, written),
        (1, vec!["b.rs".to_owned()], true)
    );
    assert!(item.behind.is_none());
    let b = f.wt.files(&dir).get("b.rs").cloned().unwrap_or_default();
    assert!(b.starts_with("<<<<<<<"), "{b}");

    ok(
        &f.core,
        json!({"method": "review.comment", "params": {"id": "r1", "text": "fix it"}}),
    )
    .await;
    until(&mut rx, "s2", AgentStatus::Idle).await;
    let sent: Vec<(MessageFrom, String)> = transcript(&f.core, "s2")
        .await
        .into_iter()
        .filter_map(|m| match m {
            AgentMessage::UserText { text, from, .. } => Some((from, text)),
            _ => None,
        })
        .collect();
    // Ovra's finish note may follow it: the turn changed files and asked
    // for no review (ADR 0042 decision 8).
    let note = sent
        .iter()
        .rev()
        .find(|(_, text)| !text.starts_with(crate::orchestration::parts::FINISH))
        .unwrap_or_else(|| panic!("no note: {sent:?}"));
    assert_eq!(note.0, MessageFrom::Ovra);
    assert!(
        note.1
            .contains("latest changes into your worktree (1 file)"),
        "{}",
        note.1
    );
    assert!(note.1.contains("conflict markers"), "{}", note.1);
    // The same bans as every other way markers reach an agent.
    assert!(
        note.1.contains(crate::orchestration::resolve::RULES),
        "{}",
        note.1
    );
    assert!(
        note.1.contains("<untrusted origin=\"file names\">b.rs<"),
        "{}",
        note.1
    );
}

#[tokio::test]
async fn an_update_waits_until_the_worker_is_idle() {
    let bash = Step::Use {
        tool: "Bash",
        input: json!({"command": "make"}),
    };
    let f = fx(vec![vec![Step::Say("on it")], vec![bash]]).await;
    let mut rx = f.core.subscribe();
    worker(&f, &mut rx).await;
    f.wt.put(ROOT, "c.rs", "new\n");
    ok(
        &f.core,
        json!({"method": "review.comment", "params": {"id": "r1", "text": "more"}}),
    )
    .await;
    until(&mut rx, "s2", AgentStatus::WaitingForApproval).await;
    let busy = call(
        &f.core,
        json!({"method": "review.update", "params": {"id": "r1"}}),
    )
    .await;
    assert_eq!(code(busy), ErrorCode::Conflict);
}

#[tokio::test]
async fn a_review_read_before_the_update_cannot_be_kept() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    worker(&f, &mut rx).await;
    let before = approval(&f.core, "r1", json!(null)).await;
    f.wt.put(ROOT, "c.rs", "new\n");
    update(&f, false).await;
    assert_eq!(code(call(&f.core, before).await), ErrorCode::Conflict);
}

#[tokio::test]
async fn pushed_work_is_not_updated_under_its_pull_request() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    worker(&f, &mut rx).await;
    f.wt.put(ROOT, "c.rs", "new\n");
    // A comment reopened a published item: it is open, but its pull request stays.
    f.core.orchestration_state().lock().reviews[0].pull_request =
        Some(crate::protocol::pr::PullRequest {
            number: 1,
            url: "https://github.com/o/r/pull/1".into(),
            remote: "origin".into(),
            repo: None,
            base: "main".into(),
            branch: "ovra/w".into(),
            pushed: "c1".into(),
            start: None,
            status: None,
        });
    let refused = call(
        &f.core,
        json!({"method": "review.update", "params": {"id": "r1"}}),
    )
    .await;
    assert_eq!(code(refused), ErrorCode::Conflict);
}

#[tokio::test]
async fn files_one_side_deleted_are_not_merged() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let dir = worker(&f, &mut rx).await;
    f.wt.delete(ROOT, "b.rs");
    let refused = call(
        &f.core,
        json!({"method": "review.update", "params": {"id": "r1", "conflicts": true}}),
    )
    .await;
    assert_eq!(code(refused), ErrorCode::Conflict);
    assert_eq!(
        f.wt.files(&dir).get("b.rs").map(String::as_str),
        Some("worker b\n")
    );
}

#[tokio::test]
async fn undecided_changes_of_the_direct_agent_stay_out_of_workers() {
    let f = DirectFx::start().await;
    f.wt.put(&f.worktree, "b.rs", "worker\n");
    f.direct_writes("d.rs", "direct\n").await;
    let item = f.worker_item().await;
    assert_eq!(item.behind.map(|b| b.files), Some(1));
    let refused = call(
        &f.core,
        json!({"method": "review.update", "params": {"id": item.id.0}}),
    )
    .await;
    assert_eq!(code(refused), ErrorCode::Conflict);
    assert!(!f.wt.files(&f.worktree).contains_key("d.rs"));
    // And a direct item is never behind.
    let direct = reviews(&f.core)
        .await
        .into_iter()
        .find(|i| i.mode == SessionMode::Direct);
    assert_eq!(direct.map(|d| d.behind), Some(None));
}

/// A second part `s3` ("v") that changed `b.rs` too, and is idle.
async fn second_part(f: &Fx, rx: &mut broadcast::Receiver<Event>, b: &str) -> String {
    let boss = caller("s1", ToolRole::Coordinator);
    let other = f.core.spawn_agent(&boss, "v", "y", false).await;
    let other = other.unwrap_or_else(|e| panic!("{e}"));
    until(rx, "s3", AgentStatus::Idle).await;
    f.wt.put(&other.worktree, "b.rs", b);
    other.worktree
}

/// The open item of `session`.
async fn item_of(f: &Fx, session: &str) -> ReviewItem {
    reviews(&f.core)
        .await
        .into_iter()
        .find(|i| i.session.0 == session && i.state == ReviewState::Open)
        .unwrap_or_else(|| panic!("no open item of {session}"))
}

#[tokio::test]
async fn keeping_a_part_after_another_merges_the_files_both_changed() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    worker(&f, &mut rx).await;
    // The second part writes the same b.rs as the first: the merge is clean.
    let dir = second_part(&f, &mut rx, "worker b\n").await;
    f.wt.put(&dir, "c.rs", "v\n");
    let first = item_of(&f, "s2").await;
    ok(&f.core, approval(&f.core, &first.id.0, json!(null)).await).await;

    let second = item_of(&f, "s3").await;
    let behind = second.behind.clone().unwrap_or_else(|| panic!("behind"));
    assert_eq!(
        (behind.clashes, behind.merges),
        (vec!["b.rs".to_owned()], true)
    );
    let done = ok(
        &f.core,
        approval(&f.core, &second.id.0, json!("Add c")).await,
    )
    .await;
    let Response::Review(ReviewResponse::Done {
        item, conflicts, ..
    }) = done
    else {
        panic!("unexpected {done:?}");
    };
    assert_eq!(item.state, ReviewState::Approved);
    assert!(conflicts.is_empty(), "{conflicts:?}");
    // The merged Keep's commit names the task, as any Keep's does.
    let committed = f.wt.committed.lock().map(|c| c.clone()).unwrap_or_default();
    assert_eq!(
        committed.iter().map(|c| c.2.as_str()).collect::<Vec<_>>(),
        ["Add c\n\nOvra-Task: s1"]
    );
    let main = f.wt.files(ROOT);
    assert_eq!(main.get("b.rs").map(String::as_str), Some("worker b\n"));
    assert_eq!(main.get("c.rs").map(String::as_str), Some("v\n"));
    assert_eq!(main.get("a.rs").map(String::as_str), Some("one\nworker\n"));
}

#[tokio::test]
async fn parts_that_do_not_merge_leave_those_files_for_the_person_and_write_nothing_into_the_copy()
{
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    worker(&f, &mut rx).await;
    let dir = second_part(&f, &mut rx, "other b\n").await;
    f.wt.put(&dir, "c.rs", "v\n");
    let first = item_of(&f, "s2").await;
    ok(&f.core, approval(&f.core, &first.id.0, json!(null)).await).await;

    let second = item_of(&f, "s3").await;
    let done = ok(&f.core, approval(&f.core, &second.id.0, json!(null)).await).await;
    let Response::Review(ReviewResponse::Done {
        item, conflicts, ..
    }) = done
    else {
        panic!("unexpected {done:?}");
    };
    assert_eq!(item.state, ReviewState::PartlyApproved);
    assert_eq!(conflicts, ["b.rs"]);
    let main = f.wt.files(ROOT);
    assert_eq!(
        main.get("b.rs").map(String::as_str),
        Some("worker b\n"),
        "the kept part stays"
    );
    assert_eq!(main.get("c.rs").map(String::as_str), Some("v\n"));
    assert_eq!(
        f.wt.files(&dir).get("b.rs").map(String::as_str),
        Some("other b\n"),
        "nothing written into the part's copy"
    );
}

/// Ovra's or the lead's own Keep of a part whose lines clash with the
/// project: no side is dropped for the person to pick later; the part's
/// agent combines both (transcript review 2026-12-08, item 2).
#[tokio::test]
async fn an_agents_keep_of_clashing_lines_hands_them_to_the_parts_agent() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    worker(&f, &mut rx).await;
    let dir = second_part(&f, &mut rx, "other b\n").await;
    let first = item_of(&f, "s2").await;
    ok(&f.core, approval(&f.core, &first.id.0, json!(null)).await).await;

    let second = item_of(&f, "s3").await;
    let refused = crate::orchestration::behind::merge_for_keep(
        &f.core,
        &second.id,
        second.fingerprint.clone(),
        false,
        true,
    )
    .await;
    let Err(e) = refused else {
        panic!("kept {refused:?}")
    };
    insta::assert_snapshot!(e.message, @"b.rs changed on the same lines here and in the project; its agent combines both now and asks for review again");
    let copy = f.wt.files(&dir);
    assert!(
        copy.get("b.rs").is_some_and(|b| b.contains("<<<<<<<")),
        "{copy:?}"
    );
    assert_eq!(
        f.wt.files(ROOT).get("b.rs").map(String::as_str),
        Some("worker b\n")
    );
    let told = transcript(&f.core, "s3").await.into_iter().any(|m| {
        matches!(m, AgentMessage::UserText { text, from: MessageFrom::Ovra, .. } if text.contains(crate::orchestration::resolve::RULES))
    });
    assert!(told, "the part's agent hears to combine them");
}

#[tokio::test]
async fn a_keep_refused_for_its_own_reasons_brings_nothing_in() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let dir = worker(&f, &mut rx).await;
    f.wt.put(ROOT, "b.rs", "worker b\n");
    let mut empty = approval(&f.core, "r1", json!("  ")).await;
    assert_eq!(
        code(call(&f.core, empty.take()).await),
        ErrorCode::BadRequest
    );
    assert_eq!(
        f.wt.files(&dir).get("b.rs").map(String::as_str),
        Some("worker b\n")
    );
    let item = reviews(&f.core).await.remove(0);
    assert_eq!(
        item.behind.map(|b| b.clashes),
        Some(vec!["b.rs".to_owned()]),
        "base unchanged"
    );
}

#[tokio::test]
async fn one_agent_in_its_own_copy_does_not_merge_on_keep() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    f.wt.put(ROOT, "b.rs", "b\n");
    ok(
        &f.core,
        json!({"method": "orchestration.start", "params": {"project": "p1", "prompt": "x", "solo": true, "model": "opus"}}),
    )
    .await;
    until(&mut rx, "s1", AgentStatus::Idle).await;
    let dir = reviews(&f.core).await;
    assert!(dir.is_empty() || dir[0].behind.is_none());
    let worktree = f.core.orchestration_state().lock().reviews[0]
        .workspace
        .dir
        .clone();
    let worktree = worktree.to_string_lossy().into_owned();
    f.wt.put(&worktree, "b.rs", "agent b\n");
    f.wt.put(&worktree, "c.rs", "c\n");
    f.wt.put(ROOT, "b.rs", "mine b\n");
    let item = reviews(&f.core).await.remove(0);
    assert_eq!(item.behind.as_ref().map(|b| b.merges), Some(false));
    ok(&f.core, approval(&f.core, &item.id.0, json!(null)).await).await;
    // The clashing file is left out, as before: nothing merged.
    assert_eq!(reviews(&f.core).await[0].state, ReviewState::PartlyApproved);
}

#[tokio::test]
async fn a_part_read_before_the_project_moved_is_still_checked_before_the_merge() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let dir = worker(&f, &mut rx).await;
    let before = approval(&f.core, "r1", json!(null)).await;
    // The part changes again after the person looked, and the project moves on.
    f.wt.put(&dir, "a.rs", "changed again\n");
    f.wt.put(ROOT, "b.rs", "mine\n");
    assert_eq!(code(call(&f.core, before).await), ErrorCode::Conflict);
    assert_eq!(
        f.wt.files(&dir).get("b.rs").map(String::as_str),
        Some("worker b\n"),
        "nothing brought in"
    );
}

#[tokio::test]
async fn a_write_to_the_part_after_its_merge_makes_keep_refuse() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    worker(&f, &mut rx).await;
    let dir = second_part(&f, &mut rx, "worker b\n").await;
    let first = item_of(&f, "s2").await;
    ok(&f.core, approval(&f.core, &first.id.0, json!(null)).await).await;

    let second = item_of(&f, "s3").await;
    let merged = crate::orchestration::behind::merge_for_keep(
        &f.core,
        &second.id,
        second.fingerprint.clone(),
        false,
        false,
    )
    .await
    .unwrap_or_else(|e| panic!("{e}"));
    let crate::orchestration::behind::ForKeep::Ready(merged) = merged else {
        panic!("held {merged:?}")
    };
    assert_ne!(merged, second.fingerprint, "the merge moved the base");
    f.wt.put(&dir, "z.rs", "unseen\n");
    let refused = call(
        &f.core,
        json!({"method": "review.approve", "params": {"id": second.id.0, "commit": null, "fingerprint": merged}}),
    )
    .await;
    assert_eq!(code(refused), ErrorCode::Conflict);
    assert!(!f.wt.files(ROOT).contains_key("z.rs"));
}
