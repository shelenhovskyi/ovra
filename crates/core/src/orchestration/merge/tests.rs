use serde_json::json;

use super::super::publish::tests::{Fx, call, dir, fx_in, lock, ok};
use crate::fakes::Step;
use crate::protocol::Event;
use crate::protocol::agents::SessionId;
use crate::protocol::audit::{AuditEvent, AuditRange};
use crate::protocol::permissions::PermissionsEvent;
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{AuditLog, MergeOutcome, ToolCaller, ToolRole, Worktrees};
use crate::{MergeArgs, MergeDone};

fn worker() -> ToolCaller {
    ToolCaller {
        session: SessionId("s2".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Worker,
    }
}

fn args(resolved: bool) -> MergeArgs {
    MergeArgs {
        from: "feature".into(),
        into: "dev".into(),
        message: None,
        resolved,
    }
}

/// A worker `w` at `level`, with branches `dev` (`d1`) and `feature`
/// (`f1`) in the project, and `outcomes` for what git finds.
async fn fx(level: &str, outcomes: Vec<MergeOutcome>) -> Fx {
    let f = fx_in(vec![vec![Step::Say("done")]], None).await;
    let set = json!({"method": "agents.set_access", "params": {"session": "s2", "level": level}});
    ok(&f.core, set).await;
    let mut branches = lock(&f.wt.branches);
    branches.insert("dev".into(), "d1".into());
    branches.insert("feature".into(), "f1".into());
    drop(branches);
    lock(&f.wt.merge_outcomes).extend(outcomes);
    f
}

async fn merge(f: &Fx, resolved: bool) -> Result<MergeDone, ProtocolError> {
    f.core.merge_branches(&worker(), args(resolved)).await
}

fn merged_events(f: &Fx) -> Vec<(String, String, String)> {
    let events = f
        .audit
        .list(&ProjectId("p1".into()), AuditRange::default(), 100);
    events
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| match e.event {
            AuditEvent::BranchMerged {
                branch,
                old,
                commit,
                ..
            } => Some((branch, old, commit)),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn a_clean_merge_moves_the_branch_without_a_card_at_auto() {
    let f = fx("auto", vec![MergeOutcome::Commit("m1".into())]).await;
    let done = merge(&f, false).await;
    assert_eq!(
        done.ok(),
        Some(MergeDone::Merged {
            commit: "m1".into()
        })
    );
    assert_eq!(
        *lock(&f.wt.advanced),
        [("dev".to_owned(), "d1".to_owned(), "m1".to_owned())]
    );
    assert_eq!(
        merged_events(&f),
        [("dev".into(), "d1".into(), "m1".into())]
    );
    // Merged already: nothing moves.
    assert_eq!(merge(&f, false).await.ok(), Some(MergeDone::UpToDate));
    // The person's changes in the way: nothing merged, and the agent hears why.
    *lock(&f.wt.refuse_advance) = Some("your local changes would be overwritten".into());
    lock(&f.wt.merge_outcomes).push_back(MergeOutcome::Commit("m2".into()));
    let refused = merge(&f, false).await.map_err(|e| (e.code, e.message));
    let Err((ErrorCode::Conflict, why)) = refused else {
        panic!("{refused:?}");
    };
    assert!(why.ends_with("nothing was merged"), "{why}");
}

#[tokio::test]
async fn conflicts_wait_in_the_worktree_until_the_worker_resolves_them() {
    // The merged tree: the project's files with markers in a.rs.
    let marked = "<<<<<<< dev\ndev\n=======\nfeature\n>>>>>>> feature\n";
    let f = fx("work_alone", Vec::new()).await;
    f.wt.put("/merged", "a.rs", marked);
    let tree = f.wt.snapshot("/merged".into()).await.unwrap_or_default();
    lock(&f.wt.merge_outcomes).push_back(MergeOutcome::Conflicts {
        tree,
        conflicts: vec!["a.rs".into()],
        whole: Vec::new(),
    });
    let done = merge(&f, false).await;
    assert_eq!(
        done.ok(),
        Some(MergeDone::Conflicts {
            files: vec!["a.rs".into()]
        })
    );
    assert_eq!(
        f.wt.files(dir()).get("a.rs").map(String::as_str),
        Some(marked)
    );
    assert!(lock(&f.wt.advanced).is_empty());

    // Markers left: refused, still waiting.
    let refused = merge(&f, true).await.map_err(|e| e.code);
    assert_eq!(refused, Err(ErrorCode::Conflict));
    f.wt.put(dir(), "a.rs", "dev and feature\n");
    let done = merge(&f, true).await;
    let Ok(MergeDone::Merged { commit }) = done else {
        panic!("{done:?}");
    };
    assert_eq!(
        *lock(&f.wt.advanced),
        [("dev".to_owned(), "d1".to_owned(), commit.clone())]
    );
    // The worktree is back as it was: the merge left the worker no work.
    assert_eq!(
        f.wt.files(dir()).get("a.rs").map(String::as_str),
        Some("one\n")
    );
    let again = merge(&f, true).await.map_err(|e| e.code);
    assert_eq!(again, Err(ErrorCode::Conflict));
}

#[tokio::test]
async fn at_edit_files_the_person_allows_each_merge() {
    let f = fx("edit_files", vec![MergeOutcome::Commit("m1".into())]).await;
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let merging = tokio::spawn(async move { core.merge_branches(&worker(), args(false)).await });
    let request = loop {
        match crate::Core::next_event(&mut rx).await {
            Some(Event::Permissions(PermissionsEvent::Requested(r))) => break *r,
            Some(_) => {}
            None => panic!("core closed"),
        }
    };
    assert_eq!(
        (request.tool.as_str(), request.title.as_deref()),
        ("Merge", Some("Merge feature into dev"))
    );
    let deny = json!({"method": "permissions.answer",
        "params": {"id": request.id, "decision": "deny"}});
    assert!(call(&f.core, deny).await.is_ok());
    let done = merging.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(done.map_err(|e| e.code), Err(ErrorCode::Forbidden));
    assert!(lock(&f.wt.advanced).is_empty());

    let boss = ToolCaller {
        session: SessionId("s1".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Coordinator,
    };
    let refused = f.core.merge_branches(&boss, args(false)).await;
    assert_eq!(refused.map_err(|e| e.code), Err(ErrorCode::Forbidden));
}

#[tokio::test]
async fn agents_branches_and_protected_conflicts_are_never_merged() {
    let f = fx("auto", vec![MergeOutcome::Commit("m1".into())]).await;
    for (from, into) in [
        ("ovra/t1/other", "main"),
        ("origin/ovra/t1/other", "main"),
        ("feature", "ovra/t1/worker"),
    ] {
        let args = MergeArgs {
            from: from.into(),
            into: into.into(),
            message: None,
            resolved: false,
        };
        let refused = f.core.merge_branches(&worker(), args).await;
        assert_eq!(
            refused.map_err(|e| e.code),
            Err(ErrorCode::Forbidden),
            "{from}"
        );
    }
    assert!(lock(&f.wt.advanced).is_empty());

    // A conflict in a protected file stays out of the worktree.
    let f = fx("auto", Vec::new()).await;
    f.wt.put("/merged", ".envrc", "<<<<<<< dev\n");
    let tree = f.wt.snapshot("/merged".into()).await.unwrap_or_default();
    lock(&f.wt.merge_outcomes).push_back(MergeOutcome::Conflicts {
        tree,
        conflicts: vec![".envrc".into()],
        whole: Vec::new(),
    });
    let refused = merge(&f, false).await;
    assert_eq!(refused.map_err(|e| e.code), Err(ErrorCode::Forbidden));
    assert!(!f.wt.files(dir()).contains_key(".envrc"));
}

#[tokio::test]
async fn a_waiting_merge_holds_review_and_keep() {
    let marked = "<<<<<<< dev\ndev\n=======\nfeature\n>>>>>>> feature\n";
    let f = fx("work_alone", Vec::new()).await;
    let item = super::super::publish::tests::item(&f.core).await;
    f.wt.put("/merged", "a.rs", marked);
    let tree = f.wt.snapshot("/merged".into()).await.unwrap_or_default();
    lock(&f.wt.merge_outcomes).push_back(MergeOutcome::Conflicts {
        tree,
        conflicts: vec!["a.rs".into()],
        whole: Vec::new(),
    });
    assert!(merge(&f, false).await.is_ok());
    let asked = f.core.request_review(&worker(), None, "Done").await;
    assert_eq!(asked.map_err(|e| e.code), Err(ErrorCode::Conflict));
    let keep = json!({"method": "review.approve", "params": {
        "id": item.id, "commit": null, "fingerprint": item.fingerprint}});
    let kept = call(&f.core, keep).await.map(|_| ()).map_err(|e| e.code);
    assert_eq!(kept, Err(ErrorCode::Conflict));
    assert!(lock(&f.wt.committed).is_empty());
}
