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
