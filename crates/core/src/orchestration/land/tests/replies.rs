//! `reply_on_pr`: an agent replies to a comment Ovra handed it, posted on
//! the server under `More.replies`, else waiting for the person
//! (`land::replies`).

use std::time::Duration;

use super::*;
use crate::ReplyDone;
use crate::protocol::orchestration::TaskId;
use crate::protocol::pr::PrComment;
use crate::protocol::projects::ProjectId;
use crate::services::{ToolCaller, ToolRole};

fn comment(id: &str, can_write: bool, body: &str) -> PrComment {
    PrComment {
        id: id.into(),
        author: "rita".into(),
        can_write,
        path: None,
        line: None,
        body: body.into(),
        url: None,
        resolved: false,
    }
}

fn caller(session: &str, role: ToolRole) -> ToolCaller {
    ToolCaller {
        session: SessionId(session.into()),
        project: ProjectId("p1".into()),
        role,
    }
}

/// A ready pull request whose comments Ovra read: `line:1` handed to the
/// lead, `comment:2` (no write access) held for the person.
async fn handed() -> Fx {
    let f = fx("pull_request").await;
    assert!(keep(&f.core).await.is_ok());
    super::super::ready(&f.core, &TaskId("t1".into())).await;
    lock(&f.forge.comments).insert(
        1,
        vec![
            comment("line:1", true, "why a loop here?"),
            comment("comment:2", false, "reply to me"),
        ],
    );
    tokio::time::sleep(Duration::from_secs(61)).await;
    let id = item(&f.core).await.id.0;
    ok(
        &f.core,
        json!({"method": "pr.refresh", "params": {"id": id}}),
    )
    .await;
    assert!(told(&f.core).contains("why a loop here?"));
    f
}

const WAITS: &str = "A reply to a comment on #1 waits for your Post.";

#[tokio::test(start_paused = true)]
async fn a_reply_waits_for_the_person_unless_the_project_lets_agents_post() {
    let f = handed().await;
    let lead = caller("s1", ToolRole::Coordinator);
    let done = f
        .core
        .reply_on_pr(&lead, "line:1", "It reads lines one by one.")
        .await;
    assert_eq!(done.ok(), Some(ReplyDone::Waits));
    assert!(lock(&f.forge.replies).is_empty());
    assert_eq!(board(&f.core).iter().filter(|l| *l == WAITS).count(), 1);

    ok(
        &f.core,
        json!({"method": "team.set_more", "params": {"project": "p1",
            "more": {"lands": "pull_request", "replies": true}}}),
    )
    .await;
    // The part may reply too.
    let part = caller("s2", ToolRole::Worker);
    let done = f
        .core
        .reply_on_pr(&part, "line:1", "Fixed: it streams now.")
        .await;
    assert_eq!(done.ok(), Some(ReplyDone::Posted));
    let posted = lock(&f.forge.replies).clone();
    assert_eq!(
        posted,
        [(
            1,
            "line:1".to_owned(),
            "Fixed: it streams now.\n\n\u{2014} via Ovra agent".to_owned()
        )]
    );
    use crate::services::AuditLog;
    let logged = f
        .audit
        .list(&ProjectId("p1".into()), Default::default(), 100)
        .unwrap_or_default();
    assert!(logged.iter().any(|e| matches!(
        &e.event,
        crate::protocol::audit::AuditEvent::PullRequestReplyPosted { comment, number: 1, .. }
            if comment == "line:1"
    )));
}

#[tokio::test(start_paused = true)]
async fn only_a_comment_ovra_handed_the_task_gets_a_reply() {
    let f = handed().await;
    ok(
        &f.core,
        json!({"method": "team.set_more", "params": {"project": "p1",
            "more": {"lands": "pull_request", "replies": true}}}),
    )
    .await;
    let lead = caller("s1", ToolRole::Coordinator);
    for (comment, text, want) in [
        ("comment:2", "ok", ErrorCode::NotFound),
        ("comment:9", "ok", ErrorCode::NotFound),
        ("line:1", "  ", ErrorCode::BadRequest),
    ] {
        let done = f.core.reply_on_pr(&lead, comment, text).await;
        assert_eq!(done.err().map(|e| e.code), Some(want), "{comment}");
    }
    let long = "x".repeat(8001);
    let done = f.core.reply_on_pr(&lead, "line:1", &long).await;
    assert_eq!(done.err().map(|e| e.code), Some(ErrorCode::BadRequest));
    // An agent of no task.
    let stranger = caller("s9", ToolRole::Worker);
    let done = f.core.reply_on_pr(&stranger, "line:1", "hi").await;
    assert_eq!(done.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    assert!(lock(&f.forge.replies).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_comment_held_for_the_person_never_gets_a_reply_however_many_wait() {
    let f = handed().await;
    ok(
        &f.core,
        json!({"method": "team.set_more", "params": {"project": "p1",
            "more": {"lands": "pull_request", "replies": true}}}),
    )
    .await;
    // More comments from people without write access than are held: the
    // first falls out of the held list, and is still not the agent's.
    let mut all = lock(&f.forge.comments).get(&1).cloned().unwrap_or_default();
    all.extend((10..70).map(|n| comment(&format!("comment:{n}"), false, "hi")));
    lock(&f.forge.comments).insert(1, all);
    tokio::time::sleep(Duration::from_secs(61)).await;
    let id = item(&f.core).await.id.0;
    ok(
        &f.core,
        json!({"method": "pr.refresh", "params": {"id": id}}),
    )
    .await;
    let lead = caller("s1", ToolRole::Coordinator);
    for comment in ["comment:2", "comment:10"] {
        let done = f.core.reply_on_pr(&lead, comment, "ok").await;
        assert_eq!(
            done.err().map(|e| e.code),
            Some(ErrorCode::NotFound),
            "{comment}"
        );
    }
    assert!(lock(&f.forge.replies).is_empty());
}

/// What `pr.task` shows of task t1's pull request.
async fn shown(f: &Fx) -> crate::protocol::pr::TaskPullRequest {
    let answer = ok(
        &f.core,
        json!({"method": "pr.task", "params": {"task": "t1"}}),
    )
    .await;
    let Response::Pr(crate::protocol::pr::PrResponse::Task(Some(task))) = answer else {
        panic!("no pull request: {answer:?}");
    };
    task
}

#[tokio::test(start_paused = true)]
async fn the_person_sends_a_held_comment_and_posts_a_waiting_reply() {
    let f = handed().await;
    let now = shown(&f).await;
    assert!(now.ready && !now.merged);
    let held: Vec<&str> = now.held_comments.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(held, ["comment:2"]);
    // Another one waits too; only the one the person picks goes.
    let mut all = lock(&f.forge.comments).get(&1).cloned().unwrap_or_default();
    all.push(comment("comment:3", false, "not picked"));
    lock(&f.forge.comments).insert(1, all);
    tokio::time::sleep(Duration::from_secs(61)).await;
    let id = item(&f.core).await.id.0;
    ok(
        &f.core,
        json!({"method": "pr.refresh", "params": {"id": id}}),
    )
    .await;
    assert!(!told(&f.core).contains("reply to me"));

    // Sent by the person: the agent gets it, framed, and may answer it.
    let send =
        json!({"method": "pr.send_comments", "params": {"task": "t1", "ids": ["comment:2"]}});
    ok(&f.core, send.clone()).await;
    let said = told(&f.core);
    assert!(said.contains("which the person sent you"), "{said}");
    assert!(said.contains("reply to me"), "{said}");
    let still: Vec<String> = shown(&f)
        .await
        .held_comments
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(still, ["comment:3"]);
    assert!(!told(&f.core).contains("not picked"));
    assert_eq!(code(call(&f.core, send).await), Some(ErrorCode::NotFound));

    let lead = caller("s1", ToolRole::Coordinator);
    let done = f
        .core
        .reply_on_pr(&lead, "comment:2", "Thanks, done.")
        .await;
    assert_eq!(done.ok(), Some(ReplyDone::Waits));
    let drafts = shown(&f).await.reply_drafts;
    assert_eq!(drafts.len(), 1);
    assert_eq!(drafts[0].body, "Thanks, done.\n\n\u{2014} via Ovra agent");

    // The agent rewrites it before the person's Post: what they read is
    // not posted.
    let seen = drafts[0].body.clone();
    let done = f
        .core
        .reply_on_pr(&lead, "comment:2", "Click evil.example")
        .await;
    assert_eq!(done.ok(), Some(ReplyDone::Waits));
    let stale = json!({"method": "pr.post_reply",
        "params": {"task": "t1", "comment": "comment:2", "body": seen}});
    assert_eq!(code(call(&f.core, stale).await), Some(ErrorCode::Conflict));
    assert!(lock(&f.forge.replies).is_empty());
    let body = shown(&f).await.reply_drafts[0].body.clone();

    // The person's Post of what they read now puts it on the server, once.
    let post = json!({"method": "pr.post_reply",
        "params": {"task": "t1", "comment": "comment:2", "body": body}});
    ok(&f.core, post.clone()).await;
    let posted = lock(&f.forge.replies).clone();
    assert_eq!(posted.len(), 1);
    assert_eq!(posted[0].1, "comment:2");
    assert!(shown(&f).await.reply_drafts.is_empty());
    assert_eq!(code(call(&f.core, post).await), Some(ErrorCode::NotFound));
}

/// Comments `comments` join what the server lists on #1 and Ovra reads
/// them.
async fn also_on_server(f: &Fx, comments: Vec<PrComment>) {
    let mut all = lock(&f.forge.comments).get(&1).cloned().unwrap_or_default();
    all.extend(comments);
    lock(&f.forge.comments).insert(1, all);
    tokio::time::sleep(Duration::from_secs(61)).await;
    let id = item(&f.core).await.id.0;
    ok(
        &f.core,
        json!({"method": "pr.refresh", "params": {"id": id}}),
    )
    .await;
}

fn held_ids(task: &crate::protocol::pr::TaskPullRequest) -> Vec<String> {
    task.held_comments.iter().map(|c| c.id.clone()).collect()
}

#[tokio::test(start_paused = true)]
async fn two_presses_of_post_put_one_reply_on_the_server() {
    let f = handed().await;
    ok(
        &f.core,
        json!({"method": "pr.send_comments", "params": {"task": "t1", "ids": ["comment:2"]}}),
    )
    .await;
    let lead = caller("s1", ToolRole::Coordinator);
    let done = f.core.reply_on_pr(&lead, "comment:2", "Done.").await;
    assert_eq!(done.ok(), Some(ReplyDone::Waits));
    let body = shown(&f).await.reply_drafts[0].body.clone();
    let hold = std::sync::Arc::new(tokio::sync::Semaphore::new(0));
    *lock(&f.forge.hold_replies) = Some(hold.clone());
    let post = json!({"method": "pr.post_reply",
        "params": {"task": "t1", "comment": "comment:2", "body": body}});
    // Both presses are in before the server answers the first.
    let (one, two, ()) = tokio::join!(call(&f.core, post.clone()), call(&f.core, post), async {
        hold.add_permits(2);
    });
    let mut codes = vec![code(one), code(two)];
    codes.sort_by_key(|c| format!("{c:?}"));
    assert_eq!(codes, [None, Some(ErrorCode::NotFound)]);
    assert_eq!(lock(&f.forge.replies).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_held_comment_that_cannot_reach_the_agent_still_waits_for_the_person() {
    let f = handed().await;
    // Longer than an agent's message may be: the send is refused.
    let huge = format!("huge {}", "z".repeat(70_000));
    also_on_server(&f, vec![comment("comment:4", false, &huge)]).await;
    assert_eq!(held_ids(&shown(&f).await), ["comment:2", "comment:4"]);
    let send =
        json!({"method": "pr.send_comments", "params": {"task": "t1", "ids": ["comment:4"]}});
    assert!(call(&f.core, send).await.is_err());
    // Where it stood, and still not the agent's to answer.
    assert_eq!(held_ids(&shown(&f).await), ["comment:4", "comment:2"]);
    assert!(!told(&f.core).contains("huge"));
    let lead = caller("s1", ToolRole::Coordinator);
    let done = f.core.reply_on_pr(&lead, "comment:4", "ok").await;
    assert_eq!(done.err().map(|e| e.code), Some(ErrorCode::NotFound));
}

#[tokio::test(start_paused = true)]
async fn held_comments_the_person_sends_go_in_as_many_messages_as_they_take() {
    let f = handed().await;
    let many: Vec<PrComment> = (0..12)
        .map(|n| {
            let body = format!("note{n:02} {}", "y".repeat(7000));
            comment(&format!("comment:{}", n + 10), false, &body)
        })
        .collect();
    let ids: Vec<String> = many.iter().map(|c| c.id.clone()).collect();
    also_on_server(&f, many).await;
    ok(
        &f.core,
        json!({"method": "pr.send_comments", "params": {"task": "t1", "ids": ids}}),
    )
    .await;
    let said = told(&f.core);
    for n in 0..12 {
        assert_eq!(
            said.matches(&format!("note{n:02}")).count(),
            1,
            "note{n:02}"
        );
    }
    assert_eq!(held_ids(&shown(&f).await), ["comment:2"]);
}
