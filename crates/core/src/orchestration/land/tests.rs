use std::path::PathBuf;

use serde_json::json;

use super::super::publish::tests::{Fx, ROOT, call, dir, files_of, fx_in, item, lock, ok, opened};
use crate::Core;
use crate::fakes::Step;
use crate::protocol::agents::SessionId;
use crate::protocol::review::ReviewState;
use crate::protocol::{ErrorCode, ProtocolError, Response};

const BRANCH: &str = "ovra/t1/w";

/// A split task whose worker `w` added `b.rs`, in a project whose tasks
/// land as `lands` says.
async fn fx(lands: &str) -> Fx {
    let f = fx_in(vec![vec![Step::Say("done")]], None).await;
    ok(
        &f.core,
        json!({"method": "team.set_more", "params": {"project": "p1",
            "more": {"lands": lands}}}),
    )
    .await;
    f
}

/// The person's Keep of the worker's item as it is shown now.
async fn keep(core: &Core) -> Result<Response, ProtocolError> {
    let shown = item(core).await;
    keep_seen(core, json!(shown.fingerprint), false).await
}

/// The person's Keep of the worker's item with `fingerprint`.
async fn keep_seen(
    core: &Core,
    fingerprint: serde_json::Value,
    include_protected: bool,
) -> Result<Response, ProtocolError> {
    let shown = item(core).await;
    let keep = json!({"method": "review.approve", "params": {
        "id": shown.id.0, "commit": null, "fingerprint": fingerprint,
        "include_protected": include_protected}});
    call(core, keep).await
}

fn code(result: Result<Response, ProtocolError>) -> Option<ErrorCode> {
    result.err().map(|e| e.code)
}

/// The project folder's files.
fn folder(f: &Fx) -> Vec<(String, String)> {
    f.wt.files(PathBuf::from(ROOT)).into_iter().collect()
}

/// What the task's coordinator was told, as one text.
fn told(core: &Core) -> String {
    let said = core
        .sessions()
        .find(&SessionId("s1".into()), |s| s.transcript())
        .unwrap_or_default();
    format!("{said:?}")
}

#[tokio::test(start_paused = true)]
async fn a_keep_lands_on_a_draft_pull_request_and_leaves_the_folder_as_it_was() {
    let f = fx("pull_request").await;
    let kept = keep(&f.core).await;
    assert!(kept.is_ok(), "{kept:?}");

    let now = item(&f.core).await;
    assert_eq!(now.state, ReviewState::Published);
    let pr = now
        .pull_request
        .unwrap_or_else(|| panic!("no pull request"));
    assert_eq!(
        (pr.number, pr.branch.as_str(), pr.base.as_str()),
        (1, BRANCH, "main")
    );
    let created = lock(&f.forge.created).clone();
    assert_eq!(created.len(), 1);
    assert!(created[0].draft, "the first landing opens a draft");
    let pushed = lock(&f.forge.pushed).clone();
    assert_eq!(
        pushed,
        [("origin".into(), pr.pushed.clone(), BRANCH.into())]
    );
    assert_eq!(
        files_of(&f.wt, &pr.pushed).await,
        [
            ("a.rs".into(), "one\n".into()),
            ("b.rs".into(), "two\n".into())
        ]
    );
    // Landing never writes the person's folder.
    assert_eq!(folder(&f), [("a.rs".into(), "one\n".into())]);
    assert!(
        told(&f.core).contains("Landed on the task's pull request #1"),
        "{}",
        told(&f.core)
    );
}

#[tokio::test(start_paused = true)]
async fn later_work_of_the_task_is_one_more_commit_on_its_pull_request() {
    let f = fx("pull_request").await;
    assert!(keep(&f.core).await.is_ok());
    let first = lock(&f.forge.pushed)[0].1.clone();

    f.wt.put(dir(), "b.rs", "three\n");
    let kept = keep(&f.core).await;
    assert!(kept.is_ok(), "{kept:?}");

    let pushed = lock(&f.forge.pushed).clone();
    assert_eq!(pushed.len(), 2);
    assert_eq!(pushed[1].2, BRANCH);
    assert_ne!(pushed[1].1, first);
    assert_eq!(
        files_of(&f.wt, &pushed[1].1).await,
        [
            ("a.rs".into(), "one\n".into()),
            ("b.rs".into(), "three\n".into())
        ]
    );
    assert_eq!(lock(&f.forge.created).len(), 1, "one pull request per task");
    let pr = item(&f.core).await.pull_request;
    assert_eq!(pr.map(|p| p.pushed), Some(pushed[1].1.clone()));
    assert_eq!(folder(&f), [("a.rs".into(), "one\n".into())]);
}

#[tokio::test(start_paused = true)]
async fn a_push_that_was_not_ovras_stops_the_next_landing() {
    let f = fx("pull_request").await;
    assert!(keep(&f.core).await.is_ok());
    let branch = ("origin".to_owned(), BRANCH.to_owned());
    lock(&f.forge.branches).insert(branch.clone(), "theirs".into());

    f.wt.put(dir(), "b.rs", "three\n");
    let refused = keep(&f.core).await.map(|_| ());
    assert_eq!(refused.map_err(|e| e.code), Err(ErrorCode::Conflict));
    assert_eq!(lock(&f.forge.pushed).len(), 1);
    assert_eq!(
        lock(&f.forge.branches).get(&branch),
        Some(&"theirs".to_owned())
    );
}

#[tokio::test(start_paused = true)]
async fn auto_without_a_signed_in_forge_keeps_in_the_folder_for_the_whole_task() {
    let f = fx("auto").await;
    lock(&f.forge.gh).signed_in = false;
    assert!(keep(&f.core).await.is_ok());
    assert_eq!(item(&f.core).await.state, ReviewState::Approved);
    assert!(lock(&f.forge.pushed).is_empty());
    assert!(folder(&f).contains(&("b.rs".into(), "two\n".into())));

    // Decided at the first Keep: after a sign-in, the task's next work
    // still lands in the folder.
    lock(&f.forge.gh).signed_in = true;
    f.wt.put(dir(), "c.rs", "four\n");
    assert!(keep(&f.core).await.is_ok());
    assert!(folder(&f).contains(&("c.rs".into(), "four\n".into())));
    assert!(lock(&f.forge.pushed).is_empty());
}

#[tokio::test(start_paused = true)]
async fn pull_request_without_a_signed_in_forge_refuses_the_keep() {
    let f = fx("pull_request").await;
    lock(&f.forge.gh).signed_in = false;
    let refused = keep(&f.core).await.map(|_| ());
    assert_eq!(refused.map_err(|e| e.code), Err(ErrorCode::Unavailable));
    assert_eq!(item(&f.core).await.state, ReviewState::Open);
    assert_eq!(folder(&f), [("a.rs".into(), "one\n".into())]);

    // Nothing was decided for the task: signed in, the Keep lands.
    lock(&f.forge.gh).signed_in = true;
    assert!(keep(&f.core).await.is_ok());
    assert_eq!(item(&f.core).await.state, ReviewState::Published);
}

#[tokio::test(start_paused = true)]
async fn a_repository_not_known_to_be_private_keeps_its_work_here_under_auto() {
    let f = fx("auto").await;
    // Public, or a forge that said nothing about it.
    lock(&f.forge.facts).private = false;
    assert!(keep(&f.core).await.is_ok());
    assert_eq!(item(&f.core).await.state, ReviewState::Approved);
    assert!(lock(&f.forge.pushed).is_empty() && lock(&f.forge.created).is_empty());
}

#[tokio::test(start_paused = true)]
async fn ovras_default_still_keeps_in_the_folder() {
    let f = fx_in(vec![vec![Step::Say("done")]], None).await;
    assert!(keep(&f.core).await.is_ok());
    assert_eq!(item(&f.core).await.state, ReviewState::Approved);
    assert!(lock(&f.forge.pushed).is_empty());
}

#[tokio::test(start_paused = true)]
async fn pull_request_in_a_repository_not_known_to_be_private_refuses_the_keep() {
    let f = fx("pull_request").await;
    lock(&f.forge.facts).private = false;
    assert_eq!(code(keep(&f.core).await), Some(ErrorCode::Unavailable));
    assert_eq!(item(&f.core).await.state, ReviewState::Open);
    assert!(lock(&f.forge.pushed).is_empty());
}

#[tokio::test(start_paused = true)]
async fn only_the_files_looked_at_land() {
    let f = fx("pull_request").await;
    // No fingerprint, or one of files that changed since, lands nothing.
    assert_eq!(
        code(keep_seen(&f.core, json!(null), false).await),
        Some(ErrorCode::BadRequest)
    );
    let seen = item(&f.core).await.fingerprint;
    f.wt.put(dir(), "b.rs", "changed\n");
    assert_eq!(
        code(keep_seen(&f.core, json!(seen), false).await),
        Some(ErrorCode::Conflict)
    );
    // A protected file lands only when the Keep includes it.
    f.wt.put(dir(), ".github/workflows/ci.yml", "on: push\n");
    let seen = json!(item(&f.core).await.fingerprint);
    let refused = keep_seen(&f.core, seen.clone(), false).await;
    assert_eq!(code(refused), Some(ErrorCode::BadRequest));
    assert!(lock(&f.forge.pushed).is_empty());
    assert!(keep_seen(&f.core, seen, true).await.is_ok());
    let pushed = lock(&f.forge.pushed)[0].1.clone();
    assert_eq!(files_of(&f.wt, &pushed).await.len(), 3);
}

#[tokio::test(start_paused = true)]
async fn a_pull_request_the_person_opened_becomes_the_tasks() {
    let f = fx("pull_request").await;
    let (_, pr) = opened(&f).await;
    f.wt.put(dir(), "b.rs", "three\n");
    let kept = keep(&f.core).await;
    assert!(kept.is_ok(), "{kept:?}");
    assert_eq!(lock(&f.forge.created).len(), 1, "no second pull request");
    let pushed = lock(&f.forge.pushed).clone();
    assert_eq!(pushed.len(), 2);
    assert_eq!(pushed[1].2, pr.branch);
}

#[tokio::test(start_paused = true)]
async fn the_next_landing_goes_on_from_the_persons_update() {
    let f = fx("pull_request").await;
    assert!(keep(&f.core).await.is_ok());
    // The person's Update moves the branch; the task's next Keep reads
    // the head from the same item, not from a copy of its own.
    f.wt.put(dir(), "b.rs", "three\n");
    let shown = item(&f.core).await;
    let update = json!({"method": "pr.update", "params": {
        "id": shown.id.0, "fingerprint": shown.fingerprint}});
    ok(&f.core, update).await;
    f.wt.put(dir(), "b.rs", "four\n");
    let kept = keep(&f.core).await;
    assert!(kept.is_ok(), "{kept:?}");
    let pushed = lock(&f.forge.pushed).clone();
    assert_eq!(pushed.len(), 3);
    assert_eq!(
        files_of(&f.wt, &pushed[2].1).await,
        [
            ("a.rs".into(), "one\n".into()),
            ("b.rs".into(), "four\n".into())
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_second_part_lands_its_own_changes_on_the_same_pull_request() {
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
    assert!(keep(&f.core).await.is_ok());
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
    let v = dir().with_file_name("v");
    f.wt.put(v, "c.rs", "five\n");
    let list = ok(
        &f.core,
        json!({"method": "review.list", "params": {"project": "p1"}}),
    )
    .await;
    let Response::Review(crate::protocol::review::ReviewResponse::List(items)) = list else {
        panic!("no list");
    };
    let shown = items.into_iter().find(|i| i.session.0 == "s3");
    let shown = shown.unwrap_or_else(|| panic!("no item of s3"));
    let keep = json!({"method": "review.approve", "params": {
        "id": shown.id.0, "commit": null, "fingerprint": shown.fingerprint}});
    let kept = call(&f.core, keep).await;
    assert!(kept.is_ok(), "{kept:?}");

    let pushed = lock(&f.forge.pushed).clone();
    assert_eq!(pushed.len(), 2);
    assert_eq!(pushed[1].2, BRANCH, "the task's one branch");
    // The second part brings only its own change onto the first's.
    assert_eq!(
        files_of(&f.wt, &pushed[1].1).await,
        [
            ("a.rs".into(), "one\n".into()),
            ("b.rs".into(), "two\n".into()),
            ("c.rs".into(), "five\n".into())
        ]
    );
    assert_eq!(lock(&f.forge.created).len(), 1);
    assert_eq!(folder(&f), [("a.rs".into(), "one\n".into())]);
}

/// Ovra's own lines on the task's board.
fn board(core: &Core) -> Vec<String> {
    use crate::protocol::projects::ProjectId;
    use crate::services::{ToolCaller, ToolRole};
    let boss = ToolCaller {
        session: SessionId("s1".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Coordinator,
    };
    let (entries, _) = core.board_read(&boss, 0).unwrap_or_else(|e| panic!("{e}"));
    entries
        .into_iter()
        .filter_map(|e| match e.body {
            crate::protocol::board::EntryBody::Ovra { text } => Some(text),
            _ => None,
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn auto_says_on_the_board_why_the_task_is_kept_here() {
    let f = fx("auto").await;
    lock(&f.forge.gh).signed_in = false;
    assert!(keep(&f.core).await.is_ok());
    let lines = board(&f.core);
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("Kept here: a pull request needs")),
        "{lines:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_forge_call_that_fails_decides_nothing() {
    let f = fx("auto").await;
    // The forge cannot read the repository it named.
    lock(&f.forge.gh).repo = Some("github.com/other/repo".into());
    assert_eq!(code(keep(&f.core).await), Some(ErrorCode::NotFound));
    assert_eq!(item(&f.core).await.state, ReviewState::Open);
    assert!(board(&f.core).iter().all(|l| !l.starts_with("Kept here")));

    lock(&f.forge.gh).repo = Some(crate::fakes::MemoryForge::REPO.into());
    assert!(keep(&f.core).await.is_ok());
    assert_eq!(item(&f.core).await.state, ReviewState::Published);
}

#[tokio::test(start_paused = true)]
async fn ovras_own_keep_lands_the_part_without_the_persons_folder() {
    use crate::protocol::projects::ProjectId;
    use crate::services::{ToolCaller, ToolRole};
    let f = fx("pull_request").await;
    ok(
        &f.core,
        json!({"method": "review.set_auto_keep", "params": {"on": true}}),
    )
    .await;
    // The person's folder holds its own edit of the part's file.
    f.wt.put(ROOT, "b.rs", "mine\n");
    let me = ToolCaller {
        session: SessionId("s2".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Worker,
    };
    let summary = "Done: add b\nChecked: cargo test passed\nLeft: Nothing";
    let asked = f.core.request_review(&me, None, summary).await;
    assert!(asked.is_ok(), "{asked:?}");
    super::super::auto_keep::run(&f.core, &SessionId("s2".into())).await;

    let now = item(&f.core).await;
    assert_eq!(now.state, ReviewState::Published, "{:?}", now.held);
    assert!(told(&f.core).contains("kept by Ovra"), "{}", told(&f.core));
    let pushed = lock(&f.forge.pushed).clone();
    assert_eq!(pushed.len(), 1);
    assert_eq!(
        files_of(&f.wt, &pushed[0].1).await,
        [
            ("a.rs".into(), "one\n".into()),
            ("b.rs".into(), "two\n".into())
        ],
        "the folder's edit never reaches the remote"
    );
    assert_eq!(
        f.wt.files(dir()).get("b.rs").map(String::as_str),
        Some("two\n")
    );
    assert_eq!(
        f.wt.files(PathBuf::from(ROOT))
            .get("b.rs")
            .map(String::as_str),
        Some("mine\n")
    );
}

/// The worker's review item as the core holds it.
fn review_entry(core: &Core) -> super::review::Entry {
    let state = core.orchestration_state();
    let guard = state.lock();
    let found = guard.reviews.iter().rfind(|r| r.session.0 == "s2").cloned();
    found.unwrap_or_else(|| panic!("no item of s2"))
}

#[tokio::test(start_paused = true)]
async fn a_linked_repositorys_work_never_goes_on_the_tasks_pull_request() {
    let f = fx("pull_request").await;
    assert!(keep(&f.core).await.is_ok());
    // The same part's item in a repository linked to the task.
    let mut linked = review_entry(&f.core);
    linked.project = crate::protocol::projects::ProjectId("p2".into());
    let wanted = super::wanted(&f.core, &linked).await;
    assert_eq!(wanted.map_err(|e| e.code), Ok(None));
    assert!(!super::may_land(&f.core, &linked));
    assert!(super::may_land(&f.core, &review_entry(&f.core)));
}

#[tokio::test(start_paused = true)]
async fn bring_in_project_changes_refuses_work_that_lands_on_a_pull_request() {
    let f = fx("pull_request").await;
    f.wt.put(ROOT, "a.rs", "theirs\n");
    let id = item(&f.core).await.id.0;
    let update = json!({"method": "review.update", "params": {"id": id}});
    assert_eq!(code(call(&f.core, update).await), Some(ErrorCode::Conflict));
    assert_eq!(
        f.wt.files(dir()).get("a.rs").map(String::as_str),
        Some("one\n")
    );
}

#[tokio::test(start_paused = true)]
async fn a_forge_that_names_no_repository_says_so() {
    let f = fx("pull_request").await;
    lock(&f.forge.gh).repo = None;
    let refused = keep(&f.core).await.err();
    let refused = refused.unwrap_or_else(|| panic!("landed without a repository"));
    assert_eq!(
        refused.message,
        "Ovra could not tell which repository the project's origin is"
    );
}

#[tokio::test(start_paused = true)]
async fn ovras_own_keep_of_work_kept_here_still_waits_on_a_clash() {
    use crate::protocol::projects::ProjectId;
    use crate::services::{ToolCaller, ToolRole};
    // Auto in a repository that is not private: the task keeps here, so
    // the folder's edit of the part's file is a clash, never left out.
    let f = fx("auto").await;
    lock(&f.forge.facts).private = false;
    ok(
        &f.core,
        json!({"method": "review.set_auto_keep", "params": {"on": true}}),
    )
    .await;
    f.wt.put(ROOT, "b.rs", "mine\n");
    let me = ToolCaller {
        session: SessionId("s2".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Worker,
    };
    let summary = "Done: add b\nChecked: cargo test passed\nLeft: Nothing";
    assert!(f.core.request_review(&me, None, summary).await.is_ok());
    super::super::auto_keep::run(&f.core, &SessionId("s2".into())).await;
    assert_eq!(item(&f.core).await.state, ReviewState::Open);
    assert_eq!(
        f.wt.files(PathBuf::from(ROOT))
            .get("b.rs")
            .map(String::as_str),
        Some("mine\n")
    );
    assert!(lock(&f.forge.pushed).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_line_that_looks_like_a_key_lands_only_once_called_fine() {
    let f = fx("pull_request").await;
    // An AWS key id, built at run time so the repository holds none.
    let line = format!("const id = \"{}{}A7KQ2ZR9XW4LM8PT\";", "AK", "IA");
    f.wt.put(dir(), "config.ts", &format!("{line}\n"));
    let refused = keep(&f.core).await.err();
    let refused = refused.unwrap_or_else(|| panic!("a key was pushed"));
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert!(
        refused.message.starts_with("config.ts:1 looks like "),
        "{}",
        refused.message
    );
    assert!(lock(&f.forge.pushed).is_empty());

    let id = item(&f.core).await.id.0;
    let fine = json!({"method": "review.key_fine",
        "params": {"id": id, "path": "config.ts", "line": 1}});
    ok(&f.core, fine).await;
    let kept = keep(&f.core).await;
    assert!(kept.is_ok(), "{kept:?}");
    assert_eq!(lock(&f.forge.pushed).len(), 1);
}

use crate::protocol::audit::AuditEvent;
use crate::protocol::pr::{CheckState, PrCheck, PrState, PrStatus};

fn ran(state: CheckState) -> PrCheck {
    PrCheck {
        name: "test".into(),
        state,
        url: None,
        run: None,
    }
}

/// Sets what the server says about pull request #1.
fn server(f: &Fx, change: impl FnOnce(&mut PrStatus)) {
    if let Some(pull) = lock(&f.forge.pulls).get_mut(&1) {
        change(pull);
    }
}

/// The project's merge agreement.
async fn agree(f: &Fx, merge: &str) {
    ok(
        &f.core,
        json!({"method": "team.set_more", "params": {"project": "p1",
            "more": {"lands": "pull_request", "merge": merge}}}),
    )
    .await;
}

/// The task's work landed and its task settled done, so the draft turned
/// ready; the server then calls it mergeable with a passed check.
/// Answers the head Ovra pushed.
async fn ready_and_green(f: &Fx) -> String {
    assert!(keep(&f.core).await.is_ok());
    let task = crate::protocol::orchestration::TaskId("t1".into());
    super::ready(&f.core, &task).await;
    server(f, |p| {
        p.merge_state = Some("CLEAN".into());
        p.checks = vec![ran(CheckState::Passed)];
    });
    lock(&f.forge.pushed)[0].1.clone()
}

/// The person's Refresh of the item's pull request.
async fn refresh(f: &Fx) {
    let id = item(&f.core).await.id.0;
    ok(
        &f.core,
        json!({"method": "pr.refresh", "params": {"id": id}}),
    )
    .await;
}

fn merge_json(head: &str) -> serde_json::Value {
    json!({"method": "pr.merge", "params": {"task": "t1", "head": head}})
}

fn merged_events(f: &Fx) -> Vec<AuditEvent> {
    use crate::services::AuditLog;
    let p1 = crate::protocol::projects::ProjectId("p1".into());
    let all = f
        .audit
        .list(&p1, Default::default(), 100)
        .unwrap_or_default();
    all.into_iter()
        .map(|e| e.event)
        .filter(|e| matches!(e, AuditEvent::PullRequestMerged { .. }))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn the_persons_merge_takes_only_the_head_they_looked_at() {
    let f = fx("pull_request").await;
    let head = ready_and_green(&f).await;
    assert_eq!(lock(&f.forge.readied).clone(), [1]);
    assert_eq!(
        code(call(&f.core, merge_json("older")).await),
        Some(ErrorCode::Conflict)
    );
    assert!(lock(&f.forge.merges).is_empty());

    ok(&f.core, merge_json(&head)).await;
    let merges = lock(&f.forge.merges).clone();
    assert_eq!(merges.len(), 1);
    let (number, asked) = &merges[0];
    assert_eq!(
        (*number, asked.head.as_str(), asked.auto),
        (1, head.as_str(), true)
    );
    assert_eq!(asked.method, crate::protocol::pr::MergeMethod::Squash);
    // Its work is in the base branch now: the item closes as kept, in
    // the project, nothing of it new; the branch Ovra made goes, and the
    // log says who merged.
    let now = item(&f.core).await;
    assert_eq!(now.state, ReviewState::Approved);
    let entry = super::review::find(&f.core, &now.id).unwrap_or_else(|e| panic!("{e}"));
    assert!(entry.in_project);
    assert_eq!(Some(entry.workspace.base), entry.published_from);
    let branch = ("origin".to_owned(), BRANCH.to_owned());
    assert!(!lock(&f.forge.branches).contains_key(&branch));
    let events = merged_events(&f);
    assert!(
        matches!(
            &events[..],
            [AuditEvent::PullRequestMerged {
                agreed: false,
                queued: false,
                number: 1,
                ..
            }]
        ),
        "{events:?}"
    );
    assert!(board(&f.core).contains(&"Merged pull request #1, on your Merge.".to_owned()));
    // Twice is refused, and so is more work on the merged pull request.
    assert_eq!(
        code(call(&f.core, merge_json(&head)).await),
        Some(ErrorCode::Conflict)
    );
}

#[tokio::test(start_paused = true)]
async fn a_repository_that_deletes_merged_branches_keeps_the_branch_to_itself() {
    let f = fx("pull_request").await;
    lock(&f.forge.facts).deletes_branch = true;
    let head = ready_and_green(&f).await;
    ok(&f.core, merge_json(&head)).await;
    let branch = ("origin".to_owned(), BRANCH.to_owned());
    assert_eq!(lock(&f.forge.branches).get(&branch), Some(&head));
}

#[tokio::test(start_paused = true)]
async fn the_agreement_merges_a_green_pull_request_by_itself() {
    let f = fx("pull_request").await;
    agree(&f, "when_green").await;
    ready_and_green(&f).await;
    refresh(&f).await;
    assert_eq!(lock(&f.forge.merges).len(), 1);
    assert!(matches!(
        &merged_events(&f)[..],
        [AuditEvent::PullRequestMerged {
            agreed: true,
            queued: false,
            ..
        }]
    ));
    let line = "Merged pull request #1, as the project's merge agreement lets Ovra.";
    assert!(board(&f.core).contains(&line.to_owned()));
}

#[tokio::test(start_paused = true)]
async fn the_agreement_merges_only_after_checks_ran_and_passed_on_ovras_head() {
    type Set = fn(&mut PrStatus);
    let cases: [(&str, Set); 9] = [
        // Read before ready's run registered: no checks yet.
        ("no checks yet", |p| p.checks = Vec::new()),
        // The draft-time runs that `if: draft == false` skipped.
        ("all skipped", |p| p.checks = vec![ran(CheckState::Skipped)]),
        ("one pending", |p| {
            p.checks = vec![ran(CheckState::Passed), ran(CheckState::Pending)]
        }),
        ("one failed", |p| {
            p.checks = vec![ran(CheckState::Passed), ran(CheckState::Failed)]
        }),
        ("merge state unknown", |p| p.merge_state = None),
        ("blocked", |p| p.merge_state = Some("BLOCKED".into())),
        ("unstable", |p| p.merge_state = Some("UNSTABLE".into())),
        ("draft", |p| p.draft = true),
        ("someone else's head", |p| p.head = "theirs".into()),
    ];
    for (case, set) in cases {
        let f = fx("pull_request").await;
        agree(&f, "when_green").await;
        ready_and_green(&f).await;
        server(&f, set);
        refresh(&f).await;
        assert!(lock(&f.forge.merges).is_empty(), "{case}: merged");
        assert_eq!(item(&f.core).await.state, ReviewState::Published, "{case}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_repository_without_checks_merges_by_the_agreement_only_once_none_came_for_long() {
    let f = fx("pull_request").await;
    agree(&f, "when_green").await;
    ready_and_green(&f).await;
    server(&f, |p| p.checks = Vec::new());
    tokio::time::sleep(std::time::Duration::from_secs(5 * 60)).await;
    assert!(
        lock(&f.forge.merges).is_empty(),
        "merged before the checks could register"
    );
    tokio::time::sleep(std::time::Duration::from_secs(6 * 60)).await;
    assert_eq!(lock(&f.forge.merges).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_task_that_works_again_is_not_merged_by_the_agreement_meanwhile() {
    let f = fx("pull_request").await;
    agree(&f, "when_green").await;
    ready_and_green(&f).await;
    let task = crate::protocol::orchestration::TaskId("t1".into());
    super::works_again(&f.core, &task);
    refresh(&f).await;
    assert!(lock(&f.forge.merges).is_empty());
    // Settled done again: it merges.
    super::ready(&f.core, &task).await;
    refresh(&f).await;
    assert_eq!(lock(&f.forge.merges).len(), 1);
    assert_eq!(lock(&f.forge.readied).clone(), [1], "ready is asked once");
}

#[tokio::test(start_paused = true)]
async fn a_merge_the_server_finishes_later_closes_the_work_then_and_takes_nothing_more_meanwhile() {
    let f = fx("pull_request").await;
    let head = ready_and_green(&f).await;
    server(&f, |p| p.checks = vec![ran(CheckState::Pending)]);
    ok(&f.core, merge_json(&head)).await;
    // The person's decision is in the log as they make it.
    assert!(matches!(
        &merged_events(&f)[..],
        [AuditEvent::PullRequestMerged {
            agreed: false,
            queued: true,
            ..
        }]
    ));
    let line = "Pull request #1 merges once its checks and the repository's rules pass.";
    assert!(board(&f.core).contains(&line.to_owned()));
    assert_eq!(item(&f.core).await.state, ReviewState::Published);
    // Nothing lands on it, and it is not merged twice, while it waits.
    f.wt.put(dir(), "b.rs", "three\n");
    assert_eq!(code(keep(&f.core).await), Some(ErrorCode::Conflict));
    assert_eq!(
        code(call(&f.core, merge_json(&head)).await),
        Some(ErrorCode::Conflict)
    );
    refresh(&f).await;
    assert_eq!(lock(&f.forge.merges).len(), 1);
    assert_eq!(lock(&f.forge.pushed).len(), 1);

    server(&f, |p| {
        p.checks = vec![ran(CheckState::Passed)];
        p.state = PrState::Merged;
    });
    // Followed until the server merged it.
    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
    assert!(board(&f.core).contains(&"Merged pull request #1, on your Merge.".to_owned()));
    // What landed closes as kept; the work after it is its own item.
    let landed = crate::protocol::review::ReviewId("r1".into());
    let landed = super::review::find(&f.core, &landed).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(landed.state, ReviewState::Approved);
    let now = item(&f.core).await;
    assert_eq!(now.state, ReviewState::Open);
    let changed: Vec<String> = now.files.iter().map(|f| f.path.clone()).collect();
    assert_eq!(changed, ["b.rs"]);
    let branch = ("origin".to_owned(), BRANCH.to_owned());
    assert!(!lock(&f.forge.branches).contains_key(&branch));
    assert_eq!(merged_events(&f).len(), 1, "the decision is logged once");
}

#[tokio::test(start_paused = true)]
async fn unless_risky_reads_the_risk_from_the_whole_pull_request() {
    let f = fx("pull_request").await;
    agree(&f, "unless_risky").await;
    assert!(keep(&f.core).await.is_ok());
    // Work that reaches the pull request without a Keep counts too.
    f.wt.put(dir(), "Cargo.toml", "[package]\n");
    let shown = item(&f.core).await;
    let update = json!({"method": "pr.update", "params": {
        "id": shown.id.0, "fingerprint": shown.fingerprint}});
    ok(&f.core, update).await;
    let task = crate::protocol::orchestration::TaskId("t1".into());
    super::ready(&f.core, &task).await;
    server(&f, |p| {
        p.merge_state = Some("CLEAN".into());
        p.checks = vec![ran(CheckState::Passed)];
    });
    refresh(&f).await;
    refresh(&f).await;
    assert!(lock(&f.forge.merges).is_empty());
    let waits: Vec<String> = board(&f.core)
        .into_iter()
        .filter(|l| l.contains("waits for your Merge"))
        .collect();
    assert_eq!(
        waits,
        ["Pull request #1 is green and waits for your Merge: changes dependencies: Cargo.toml."],
        "said once"
    );
}

#[tokio::test(start_paused = true)]
async fn unless_risky_merges_a_plain_pull_request() {
    let f = fx("pull_request").await;
    agree(&f, "unless_risky").await;
    ready_and_green(&f).await;
    refresh(&f).await;
    assert_eq!(lock(&f.forge.merges).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn without_an_agreement_nothing_merges_by_itself() {
    let f = fx("pull_request").await;
    ready_and_green(&f).await;
    refresh(&f).await;
    assert!(lock(&f.forge.merges).is_empty());
    assert_eq!(item(&f.core).await.state, ReviewState::Published);
    let line = "Pull request #1 is green and waits for your Merge.";
    assert!(board(&f.core).contains(&line.to_owned()));
}
