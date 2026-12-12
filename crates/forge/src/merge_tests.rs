//! The calls that merge in Ovra (ADR 0045) against a fake `gh`: what each
//! passes, and what each answers for GitHub's answers.

use ovra_services::Forge;
use ovra_services::protocol::ErrorCode;
use ovra_services::protocol::pr::{MergeMethod, Merged, PrMerge};

use crate::fake::{FakeGh, ok};

const REPO: &str = "github.com/o/r";

fn head() -> String {
    "a".repeat(40)
}

fn open_at(head: &str) -> String {
    format!(r#"{{"state":"OPEN","headRefOid":"{head}"}}"#)
}

fn merge(auto: bool) -> PrMerge {
    PrMerge {
        method: MergeMethod::Squash,
        head: head(),
        auto,
    }
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| (*a).to_owned()).collect()
}

fn view_call() -> Vec<String> {
    strings(&[
        "pr",
        "view",
        "7",
        "--repo",
        REPO,
        "--json",
        "state,headRefOid",
    ])
}

fn merge_call(auto: bool) -> Vec<String> {
    let head = head();
    let mut call = strings(&[
        "pr",
        "merge",
        "7",
        "--repo",
        REPO,
        "--squash",
        "--match-head-commit",
        &head,
    ]);
    if auto {
        call.push("--auto".into());
    }
    call
}

async fn merged(fake: &FakeGh, merge: PrMerge) -> Result<Merged, ErrorCode> {
    let dir = ok(tempfile::tempdir());
    let forge = fake.forge(false);
    let done = forge.merge(dir.path().into(), REPO.into(), 7, merge).await;
    done.map_err(|e| e.code)
}

#[tokio::test]
async fn a_merge_names_the_head_it_looked_at_and_never_bypasses_rules() {
    let fake = FakeGh::new("");
    fake.answer(1, &open_at(&head()), 0);
    fake.answer(3, r#"{"state":"MERGED","headRefOid":""}"#, 0);
    assert_eq!(merged(&fake, merge(false)).await, Ok(Merged::Now));
    assert_eq!(fake.calls(), [view_call(), merge_call(false), view_call()]);
    let all = fake.read("argv");
    assert!(!all.contains("--admin") && !all.contains("--delete-branch"));

    // Auto-merge set, still open: queued until the checks pass.
    let fake = FakeGh::new("");
    fake.answer(1, &open_at(&head()), 0);
    fake.answer(3, &open_at(&head()), 0);
    assert_eq!(merged(&fake, merge(true)).await, Ok(Merged::Queued));
    assert_eq!(fake.calls(), [view_call(), merge_call(true), view_call()]);

    // Nothing left to wait for: GitHub refuses auto-merge, it merges now.
    let fake = FakeGh::new("");
    fake.answer(1, &open_at(&head()), 0);
    fake.fail(2, "GraphQL: Pull request Pull request is in clean status");
    fake.answer(4, r#"{"state":"MERGED","headRefOid":""}"#, 0);
    assert_eq!(merged(&fake, merge(true)).await, Ok(Merged::Now));
    let calls = fake.calls();
    assert_eq!(calls[1..3], [merge_call(true), merge_call(false)]);

    // GitHub took it, the read after fails: queued, never an error.
    let fake = FakeGh::new("");
    fake.answer(1, &open_at(&head()), 0);
    fake.fail(3, "connection reset");
    assert_eq!(merged(&fake, merge(false)).await, Ok(Merged::Queued));
}

#[tokio::test]
async fn a_merge_is_refused_when_the_branch_moved_or_is_not_open() {
    let fake = FakeGh::new("");
    fake.answer(1, &open_at(&"b".repeat(40)), 0);
    assert_eq!(merged(&fake, merge(false)).await, Err(ErrorCode::Conflict));
    assert_eq!(fake.calls(), [view_call()]);

    let fake = FakeGh::new(r#"{"state":"CLOSED","headRefOid":""}"#);
    assert_eq!(merged(&fake, merge(false)).await, Err(ErrorCode::Conflict));
    assert_eq!(fake.calls().len(), 1);

    // It moved between the look and the merge: GitHub refuses.
    let fake = FakeGh::new("");
    fake.answer(1, &open_at(&head()), 0);
    fake.fail(
        2,
        "Head branch was modified. Review and try the merge again.",
    );
    assert_eq!(merged(&fake, merge(false)).await, Err(ErrorCode::Conflict));

    // Auto-merge refused while a check fails: nothing merges.
    let fake = FakeGh::new("");
    fake.answer(1, &open_at(&head()), 0);
    fake.fail(2, "GraphQL: Pull request is in unstable status");
    assert_eq!(merged(&fake, merge(true)).await, Err(ErrorCode::Conflict));
    assert_eq!(fake.calls().len(), 2);

    let mut bad = merge(false);
    bad.head = "HEAD".into();
    let fake = FakeGh::new("");
    assert_eq!(merged(&fake, bad).await, Err(ErrorCode::BadRequest));
    assert!(fake.calls().is_empty());
}

#[tokio::test]
async fn repo_and_ready_ask_for_exactly_what_they_read() {
    let dir = ok(tempfile::tempdir());
    let fake = FakeGh::new(
        r#"{"visibility":"PUBLIC","squashMergeAllowed":true,"mergeCommitAllowed":true,
            "rebaseMergeAllowed":false,"autoMergeAllowed":false,"deleteBranchOnMerge":true,
            "viewerPermission":"ADMIN"}"#,
    );
    let forge = fake.forge(false);
    let facts = ok(forge.repo(dir.path().into(), REPO.into()).await);
    assert_eq!(facts.methods, [MergeMethod::Squash, MergeMethod::Merge]);
    assert!(!facts.private && facts.deletes_branch && facts.can_push && !facts.auto_merge);
    ok(forge.ready(dir.path().into(), REPO.into(), 7).await);
    let fields = "visibility,squashMergeAllowed,mergeCommitAllowed,rebaseMergeAllowed,\
                  autoMergeAllowed,deleteBranchOnMerge,viewerPermission";
    assert_eq!(
        fake.calls(),
        [
            strings(&["repo", "view", REPO, "--json", fields]),
            strings(&["pr", "ready", "7", "--repo", REPO]),
        ]
    );
    let bad = forge.repo(dir.path().into(), "--repo=x/o/r".into()).await;
    assert_eq!(bad.err().map(|e| e.code), Some(ErrorCode::BadRequest));
    assert_eq!(fake.calls().len(), 2);
}

#[tokio::test]
async fn comments_are_read_in_one_query_with_only_the_number_typed() {
    let dir = ok(tempfile::tempdir());
    let fake = FakeGh::new(
        r#"{"data":{"repository":{"pullRequest":{"reviewThreads":{"nodes":[]},
            "reviews":{"nodes":[]},"comments":{"nodes":[
            {"databaseId":5,"author":{"login":"a"},"authorAssociation":"COLLABORATOR",
             "body":"ok","url":"u","createdAt":"t"}]}}}}}"#,
    );
    let found = ok(fake
        .forge(false)
        .comments(dir.path().into(), REPO.into(), 7)
        .await);
    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].id.as_str(), found[0].can_write),
        ("comment:5", true)
    );
    let call = &fake.calls()[0];
    assert_eq!(
        call[..4],
        strings(&["api", "graphql", "--hostname", "github.com"])
    );
    assert!(call[5].starts_with("query=query("), "{call:?}");
    assert_eq!(
        call[6..],
        strings(&["-f", "owner=o", "-f", "name=r", "-F", "number=7"])
    );
}

async fn reply(fake: &FakeGh, to: &str) -> Result<(), ErrorCode> {
    let dir = ok(tempfile::tempdir());
    let body = "@file -F x=y thanks https://u:tok@ci.example.com/1".to_owned();
    let forge = fake.forge(false);
    let sent = forge.reply(dir.path().into(), REPO.into(), 7, to.into(), body);
    sent.await.map_err(|e| e.code)
}

fn post(path: &str) -> Vec<String> {
    strings(&[
        "api",
        "--hostname",
        "github.com",
        "-X",
        "POST",
        path,
        "-f",
        "body=@file -F x=y thanks https://ci.example.com/1",
    ])
}

#[tokio::test]
async fn a_reply_goes_only_to_a_comment_of_this_pull_request() {
    // A reply in a thread goes under the thread's first comment.
    let line = r#"{"pull_request_url":"https://api.github.com/repos/o/r/pulls/7",
        "in_reply_to_id":10}"#;
    let fake = FakeGh::new(line);
    assert_eq!(reply(&fake, "line:11").await, Ok(()));
    let get = strings(&[
        "api",
        "--hostname",
        "github.com",
        "repos/o/r/pulls/comments/11",
    ]);
    assert_eq!(
        fake.calls(),
        [get, post("repos/o/r/pulls/7/comments/10/replies")]
    );

    let on_this = r#"{"issue_url":"https://api.github.com/repos/o/r/issues/7"}"#;
    let fake = FakeGh::new(on_this);
    assert_eq!(reply(&fake, "comment:31").await, Ok(()));
    let get = strings(&[
        "api",
        "--hostname",
        "github.com",
        "repos/o/r/issues/comments/31",
    ]);
    assert_eq!(fake.calls(), [get, post("repos/o/r/issues/7/comments")]);

    // A comment of another pull request, a review GitHub does not know on
    // this one, an id of no known kind: nothing is posted.
    let elsewhere = r#"{"issue_url":"https://api.github.com/repos/o/r/issues/70"}"#;
    let fake = FakeGh::new(elsewhere);
    assert_eq!(reply(&fake, "comment:31").await, Err(ErrorCode::NotFound));
    assert_eq!(fake.calls().len(), 1);
    let other_pull = r#"{"pull_request_url":"https://api.github.com/repos/o/r/pulls/70"}"#;
    for id in ["line:11", "review:9"] {
        let fake = FakeGh::new(other_pull);
        assert_eq!(reply(&fake, id).await, Err(ErrorCode::NotFound), "{id}");
        assert_eq!(fake.calls().len(), 1);
    }
    let fake = FakeGh::new("");
    fake.fail(1, "gh: Not Found (HTTP 404)");
    assert_eq!(reply(&fake, "review:9").await, Err(ErrorCode::NotFound));
    assert_eq!(fake.calls().len(), 1);
    for id in ["9", "line:9/../../x", "note:9"] {
        let fake = FakeGh::new("{}");
        assert_eq!(reply(&fake, id).await, Err(ErrorCode::NotFound), "{id}");
        assert!(fake.calls().is_empty());
    }
}

/// GitHub's answer on where pull request 7 waits to merge.
fn waits(in_queue: bool, auto: bool) -> String {
    let auto = if auto { r#"{"enabledAt":"t"}"# } else { "null" };
    format!(
        r#"{{"data":{{"repository":{{"pullRequest":{{"id":"PR_kw7","isInMergeQueue":{in_queue},"autoMergeRequest":{auto}}}}}}}}}"#
    )
}

fn asked_where_it_waits(call: &[String]) {
    assert_eq!(
        call[..4],
        strings(&["api", "graphql", "--hostname", "github.com"])
    );
    assert!(call[5].starts_with("query=query("), "{call:?}");
    assert_eq!(
        call[6..],
        strings(&["-f", "owner=o", "-f", "name=r", "-F", "number=7"])
    );
}

#[tokio::test]
async fn a_queued_merge_is_turned_off_by_number_and_nothing_else() {
    let dir = ok(tempfile::tempdir());
    let fake = FakeGh::new("");
    fake.answer(1, &waits(false, true), 0);
    let forge = fake.forge(false);
    ok(forge.cancel_merge(dir.path().into(), REPO.into(), 7).await);
    let calls = fake.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    asked_where_it_waits(&calls[0]);
    assert_eq!(
        calls[1],
        strings(&["pr", "merge", "7", "--repo", REPO, "--disable-auto"])
    );
    let bad = forge
        .cancel_merge(dir.path().into(), "--repo=x/o/r".into(), 7)
        .await;
    assert_eq!(bad.err().map(|e| e.code), Some(ErrorCode::BadRequest));
    assert_eq!(fake.calls().len(), 2, "a bad name calls nothing");
}

#[tokio::test]
async fn a_pull_request_in_the_merge_queue_is_taken_out_of_it_and_auto_merge_goes_off() {
    let dir = ok(tempfile::tempdir());
    let fake = FakeGh::new("{}");
    fake.answer(1, &waits(true, true), 0);
    let forge = fake.forge(false);
    ok(forge.cancel_merge(dir.path().into(), REPO.into(), 7).await);
    let calls = fake.calls();
    assert_eq!(calls.len(), 3, "{calls:?}");
    dequeued(&calls[1]);
    assert_eq!(
        calls[2],
        strings(&["pr", "merge", "7", "--repo", REPO, "--disable-auto"])
    );
    // Queued without auto-merge: taken out, nothing more.
    let fake = FakeGh::new("{}");
    fake.answer(1, &waits(true, false), 0);
    let forge = fake.forge(false);
    ok(forge.cancel_merge(dir.path().into(), REPO.into(), 7).await);
    let calls = fake.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    asked_where_it_waits(&calls[0]);
    dequeued(&calls[1]);
}

fn dequeued(call: &[String]) {
    assert_eq!(
        call[..4],
        strings(&["api", "graphql", "--hostname", "github.com"])
    );
    assert!(
        call[5].starts_with("query=mutation($id:ID!){dequeuePullRequest("),
        "{call:?}"
    );
    assert_eq!(call[6..], strings(&["-f", "id=PR_kw7"]));
}

#[tokio::test]
async fn a_pull_request_that_waits_for_nothing_is_left_alone_and_odd_answers_change_nothing() {
    let dir = ok(tempfile::tempdir());
    let fake = FakeGh::new("");
    fake.answer(1, &waits(false, false), 0);
    let forge = fake.forge(false);
    ok(forge.cancel_merge(dir.path().into(), REPO.into(), 7).await);
    assert_eq!(fake.calls().len(), 1);
    // An id that is not GitHub's shape is never passed on.
    let fake = FakeGh::new("");
    let odd = waits(true, false).replace("PR_kw7", "x\\nid=other");
    fake.answer(1, &odd, 0);
    let forge = fake.forge(false);
    let refused = forge.cancel_merge(dir.path().into(), REPO.into(), 7).await;
    assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Internal));
    assert_eq!(fake.calls().len(), 1);
    // A pull request GitHub does not know.
    let fake = FakeGh::new(r#"{"data":{"repository":{"pullRequest":null}}}"#);
    let forge = fake.forge(false);
    let missing = forge.cancel_merge(dir.path().into(), REPO.into(), 7).await;
    assert_eq!(missing.err().map(|e| e.code), Some(ErrorCode::NotFound));
}

#[tokio::test]
async fn a_dequeue_github_refuses_is_said_and_nothing_follows() {
    let dir = ok(tempfile::tempdir());
    let fake = FakeGh::new("{}");
    fake.answer(1, &waits(true, true), 0);
    fake.fail(2, "GraphQL: Pull request is not in the merge queue");
    let forge = fake.forge(false);
    let off = forge.cancel_merge(dir.path().into(), REPO.into(), 7).await;
    let e = off.err().unwrap_or_else(|| panic!("the stop worked"));
    assert!(e.message.contains("dequeuePullRequest"), "{}", e.message);
    assert_eq!(fake.calls().len(), 2);
}
