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
async fn a_project_that_names_nothing_lands_on_a_pull_request_where_one_can_open() {
    let f = fx_in(vec![vec![Step::Say("done")]], None).await;
    // The person's project says nothing of where tasks end: Ovra's default.
    ok(
        &f.core,
        json!({"method": "team.set_more", "params": {"project": "p1", "more": {}}}),
    )
    .await;
    assert!(keep(&f.core).await.is_ok());
    assert_eq!(item(&f.core).await.state, ReviewState::Published);
    assert_eq!(lock(&f.forge.created).len(), 1);
    assert_eq!(folder(&f), [("a.rs".into(), "one\n".into())]);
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
    // The pull request's head now lives on the second part's item: the
    // first part's agent cannot push under it.
    let first = ToolCaller {
        session: SessionId("s2".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Worker,
    };
    let args = crate::PushArgs {
        message: "More".into(),
        branch: Some(BRANCH.into()),
        remote: None,
        base: None,
    };
    let refused = f.core.push_work(&first, args).await;
    assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Forbidden));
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

/// Ovra's own Keep of s2's finished work (auto-keep), at s2's level.
async fn ovras_keep(f: &Fx) -> crate::protocol::review::ReviewItem {
    use crate::protocol::projects::ProjectId;
    use crate::services::{ToolCaller, ToolRole};
    ok(
        &f.core,
        json!({"method": "review.set_auto_keep", "params": {"on": true}}),
    )
    .await;
    let me = ToolCaller {
        session: SessionId("s2".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Worker,
    };
    let summary = "Done: add b\nChecked: cargo test passed\nLeft: Nothing";
    assert!(f.core.request_review(&me, None, summary).await.is_ok());
    // Ovra keeps only once the turn's end was read.
    crate::fakes::wait::until("the turn end read", || {
        !super::super::parts::ending(&f.core, &me.session)
    })
    .await;
    super::super::auto_keep::run(&f.core, &SessionId("s2".into())).await;
    item(&f.core).await
}

/// A task whose parts land on a pull request, with auto-keep on, below
/// Auto.
async fn two_part_task() -> Fx {
    let f = fx_in(vec![vec![Step::Say("done")], vec![Step::Say("done")]], None).await;
    ok(
        &f.core,
        json!({"method": "team.set_more", "params": {"project": "p1",
            "more": {"lands": "pull_request"}}}),
    )
    .await;
    ok(
        &f.core,
        json!({"method": "review.set_auto_keep", "params": {"on": true}}),
    )
    .await;
    f
}

/// The lead's second part, s3, finishes work and asks for review; Ovra
/// looks whether it keeps it.
async fn second_part_done(f: &Fx) {
    use crate::protocol::agents::{AgentStatus, AgentsEvent};
    use crate::protocol::projects::ProjectId;
    use crate::services::{ToolCaller, ToolRole};
    let boss = ToolCaller {
        session: SessionId("s1".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Coordinator,
    };
    let mut rx = f.core.subscribe();
    assert!(f.core.spawn_agent(&boss, "v", "add c", false).await.is_ok());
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
    let part = ToolCaller {
        session: SessionId("s3".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Worker,
    };
    let summary = "Done: add c\nChecked: cargo test passed\nLeft: Nothing";
    assert!(f.core.request_review(&part, None, summary).await.is_ok());
    super::super::auto_keep::run(&f.core, &SessionId("s3".into())).await;
}

/// The open item of `session`.
async fn item_of(core: &Core, session: &str) -> crate::protocol::review::ReviewItem {
    let list = ok(
        core,
        json!({"method": "review.list", "params": {"project": "p1"}}),
    )
    .await;
    let Response::Review(crate::protocol::review::ReviewResponse::List(items)) = list else {
        panic!("no list");
    };
    let found = items.into_iter().find(|i| i.session.0 == session);
    found.unwrap_or_else(|| panic!("no item of {session}"))
}

#[tokio::test]
async fn below_auto_ovra_goes_on_with_a_pull_request_the_persons_keep_opened() {
    let f = two_part_task().await;
    // The person's Keep opened it: the one press the task asks for.
    assert!(keep(&f.core).await.is_ok());
    second_part_done(&f).await;
    let pushed = lock(&f.forge.pushed).clone();
    assert_eq!(
        pushed.len(),
        2,
        "Ovra's own Keep of the second part went out"
    );
    assert_eq!(pushed[1].2, BRANCH);
}

#[tokio::test]
async fn a_push_rule_that_denies_the_branch_stops_ovra_after_the_first_pull_request_too() {
    let f = two_part_task().await;
    assert!(keep(&f.core).await.is_ok());
    let deny = json!({"method": "policy.set", "params": {"project": "p1",
        "policy": {"rules": [{"tool": "Push", "match": "origin ovra/*", "action": "deny"}]}}});
    ok(&f.core, deny).await;
    second_part_done(&f).await;
    assert_eq!(lock(&f.forge.pushed).len(), 1);
    let held = item_of(&f.core, "s3").await;
    assert_eq!(held.held, Some(crate::protocol::review::Held::Push));
}

#[tokio::test]
async fn parts_held_for_the_first_push_go_on_once_the_persons_keep_opens_it() {
    use crate::protocol::projects::ProjectId;
    use crate::services::{ToolCaller, ToolRole};
    let f = two_part_task().await;
    let first = ToolCaller {
        session: SessionId("s2".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Worker,
    };
    let summary = "Done: add b\nChecked: cargo test passed\nLeft: Nothing";
    assert!(f.core.request_review(&first, None, summary).await.is_ok());
    super::super::auto_keep::run(&f.core, &SessionId("s2".into())).await;
    second_part_done(&f).await;
    for session in ["s2", "s3"] {
        let held = item_of(&f.core, session).await.held;
        assert_eq!(held, Some(crate::protocol::review::Held::Push), "{session}");
    }
    assert!(lock(&f.forge.pushed).is_empty());
    // Looks that request_review and the turn ends started are done before
    // the press (they all hold for the push), so only the press's own look
    // can take s3 on.
    crate::fakes::wait::settle().await;
    for session in ["s2", "s3"] {
        let held = item_of(&f.core, session).await.held;
        assert_eq!(held, Some(crate::protocol::review::Held::Push), "{session}");
    }
    // One press, on either part: the other goes on by itself.
    let mut rx = f.core.subscribe();
    let shown = item_of(&f.core, "s2").await;
    let keep = json!({"method": "review.approve", "params": {
        "id": shown.id.0, "commit": null, "fingerprint": shown.fingerprint}});
    assert!(call(&f.core, keep).await.is_ok());
    while lock(&f.forge.pushed).len() < 2 {
        assert!(Core::next_event(&mut rx).await.is_some(), "core closed");
    }
    assert_eq!(item_of(&f.core, "s3").await.state, ReviewState::Published);
}

#[tokio::test]
async fn at_auto_a_deny_or_ask_rule_or_a_remote_machine_still_holds_the_push() {
    let rules = [
        ("test", Some("deny")),
        ("test", Some("ask")),
        ("remote", None),
    ];
    for (mode, action) in rules {
        let f =
            super::super::publish::tests::fx_mode(mode, vec![vec![Step::Say("done")]], None, None)
                .await;
        ok(
            &f.core,
            json!({"method": "team.set_more", "params": {"project": "p1",
                "more": {"lands": "pull_request"}}}),
        )
        .await;
        if let Some(action) = action {
            let rule = json!({"method": "policy.set", "params": {"project": "p1",
                "policy": {"rules": [{"tool": "Push", "match": "origin ovra/*", "action": action}]}}});
            ok(&f.core, rule).await;
        }
        let auto = json!({"method": "agents.set_access",
            "params": {"session": "s2", "level": "auto"}});
        ok(&f.core, auto).await;
        let now = ovras_keep(&f).await;
        assert_eq!(
            now.held,
            Some(crate::protocol::review::Held::Push),
            "{mode} {action:?} {:?}",
            now.state
        );
        assert!(lock(&f.forge.pushed).is_empty(), "{mode} {action:?}");
    }
}

#[tokio::test]
async fn below_auto_a_push_rule_for_the_task_branch_lets_ovra_open_the_pull_request() {
    // A rule for another branch lets nothing.
    let f = fx("pull_request").await;
    let main = json!({"method": "policy.set", "params": {"project": "p1",
        "policy": {"rules": [{"tool": "Push", "match": "origin main", "action": "auto"}]}}});
    ok(&f.core, main).await;
    let now = ovras_keep(&f).await;
    assert_eq!(now.held, Some(crate::protocol::review::Held::Push));
    assert!(lock(&f.forge.pushed).is_empty());

    let f = fx("pull_request").await;
    let ours = json!({"method": "policy.set", "params": {"project": "p1",
        "policy": {"rules": [{"tool": "Push", "match": "origin ovra/*", "action": "auto"}]}}});
    ok(&f.core, ours).await;
    let now = ovras_keep(&f).await;
    assert_eq!(now.state, ReviewState::Published, "{:?}", now.held);
    assert_eq!(lock(&f.forge.pushed).len(), 1);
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
    // Below Auto the task's first push waits for the person's Keep.
    let now = item(&f.core).await;
    assert_eq!(now.state, ReviewState::Open);
    assert_eq!(now.held, Some(crate::protocol::review::Held::Push));
    assert!(lock(&f.forge.pushed).is_empty());
    // At Auto the task has the person's reach: Ovra pushes it.
    ok(
        &f.core,
        json!({"method": "agents.set_access", "params": {"session": "s2", "level": "auto"}}),
    )
    .await;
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

mod comments;
mod fixes;
mod merge;
mod offline;
mod replies;

#[tokio::test]
async fn the_lead_settling_alone_at_auto_does_not_push_past_a_rule_that_asks() {
    use crate::protocol::projects::ProjectId;
    use crate::services::{ToolCaller, ToolRole};
    let f = fx("pull_request").await;
    let ask = json!({"method": "policy.set", "params": {"project": "p1",
        "policy": {"rules": [{"tool": "Push", "match": "origin ovra/*", "action": "ask"}]}}});
    ok(&f.core, ask).await;
    for session in ["s1", "s2"] {
        let auto = json!({"method": "agents.set_access",
            "params": {"session": session, "level": "auto"}});
        ok(&f.core, auto).await;
    }
    let part = ToolCaller {
        session: SessionId("s2".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Worker,
    };
    assert!(f.core.request_review(&part, None, "done").await.is_ok());
    crate::fakes::wait::until("the turn end read", || {
        !super::super::parts::ending(&f.core, &part.session)
    })
    .await;
    let lead = ToolCaller {
        session: SessionId("s1".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Coordinator,
    };
    let settled = f
        .core
        .settle_review(&lead, &[SessionId("s2".into())], crate::Settle::Keep)
        .await;
    let e = settled.err().unwrap_or_else(|| panic!("the lead pushed"));
    assert!(e.message.contains("Ovra does not push"), "{}", e.message);
    assert!(lock(&f.forge.pushed).is_empty());
    assert_eq!(item(&f.core).await.state, ReviewState::Open);
}

#[tokio::test]
async fn a_project_without_a_hosted_origin_keeps_quietly_by_default_and_says_why_when_asked() {
    let f = fx_in(vec![vec![Step::Say("done")]], None).await;
    ok(
        &f.core,
        json!({"method": "team.set_more", "params": {"project": "p1", "more": {}}}),
    )
    .await;
    lock(&f.forge.gh).host = None;
    assert!(keep(&f.core).await.is_ok());
    assert_eq!(item(&f.core).await.state, ReviewState::Approved);
    assert!(board(&f.core).is_empty(), "{:?}", board(&f.core));

    // The person chose pull requests: the Keep says why it cannot.
    let f = fx("pull_request").await;
    lock(&f.forge.gh).host = None;
    let refused = keep(&f.core).await.err();
    assert!(refused.is_some_and(|e| e.code == ErrorCode::Unavailable
        && e.message.contains("no origin remote on GitHub or GitLab")),);
    assert!(lock(&f.forge.pushed).is_empty());
}
