//! A task's lead keeps or discards its parts' work on the person's own
//! words (ADR 0030).

use super::*;
use crate::Settle;

/// A task whose idle worker `s2` wrote `b.rs` and asked for review;
/// answers its copy's folder.
async fn ready(f: &Fx) -> String {
    let mut rx = f.core.subscribe();
    start_task(&f.core, 3).await;
    until(&mut rx, "s1", AgentStatus::Idle).await;
    let lead = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&lead, "w", "x", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, "s2", AgentStatus::Idle).await;
    f.wt.put(&worker.worktree, "b.rs", "new\n");
    let asked = f
        .core
        .request_review(&caller("s2", ToolRole::Worker), None, "done")
        .await;
    assert!(asked.is_ok(), "{asked:?}");
    worker.worktree
}

/// `text` reaches the lead `s1` from `from`, and its turn ends.
async fn lead_hears(f: &Fx, text: &str, from: MessageFrom) {
    let mut rx = f.core.subscribe();
    let parts = vec![(text.to_owned(), from)];
    let sent = crate::agents::send(&f.core.agents_ctx(), sid("s1"), parts);
    assert!(sent.is_ok(), "{sent:?}");
    until(&mut rx, "s1", AgentStatus::Idle).await;
}

async fn settle(f: &Fx, agent: &str, settle: Settle) -> Result<Vec<ReviewItem>, ProtocolError> {
    let lead = caller("s1", ToolRole::Coordinator);
    f.core.settle_review(&lead, &[sid(agent)], settle).await
}

fn refused(result: Result<Vec<ReviewItem>, ProtocolError>) -> String {
    match result {
        Err(e) => format!("{:?}: {}", e.code, e.message),
        Ok(items) => panic!("settled {items:?}"),
    }
}

#[tokio::test]
async fn the_persons_words_let_the_lead_discard_once() {
    let f = fx(say()).await;
    ready(&f).await;
    lead_hears(&f, "w: reject it", MessageFrom::Person).await;

    let items = settle(&f, "s2", Settle::Discard)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(items[0].state, ReviewState::Rejected);
    assert_eq!(f.wt.files(ROOT).get("b.rs"), None);
    assert_eq!(
        audited(&f).last().map(|(_, e)| e.clone()),
        Some(AuditEvent::ReviewDecided {
            review: ReviewId("r1".into()),
            action: ReviewAction::CoordinatorDiscarded,
            files: vec!["b.rs".into()],
            more_files: 0,
            note: Some("w: reject it".into()),
        })
    );
    let told = transcript(&f.core, "s1").await.into_iter().any(|m| {
        matches!(m, AgentMessage::UserText { text, .. }
            if text.contains("had its work discarded by you on the person's words"))
    });
    assert!(told);
    // The same words settle nothing more.
    assert!(refused(settle(&f, "s2", Settle::Keep).await).starts_with("Forbidden"));
}

#[tokio::test]
async fn a_keep_on_the_persons_words_can_be_undone() {
    let f = fx(say()).await;
    ready(&f).await;
    lead_hears(&f, "keep w", MessageFrom::Person).await;

    let items = settle(&f, "s2", Settle::Keep)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(items[0].state, ReviewState::Approved);
    assert!(items[0].can_undo_keep, "{:?}", items[0]);
    assert_eq!(
        f.wt.files(ROOT).get("b.rs").map(String::as_str),
        Some("new\n")
    );
    assert!(matches!(
        audited(&f).last(),
        Some((_, AuditEvent::ReviewDecided { action: ReviewAction::CoordinatorKept, note: Some(n), .. }))
            if n == "keep w"
    ));
    ok(
        &f.core,
        json!({"method": "review.undo_keep", "params": {"id": "r1"}}),
    )
    .await;
    assert_eq!(f.wt.files(ROOT).get("b.rs"), None);
}

#[tokio::test]
async fn without_the_persons_own_words_the_lead_is_refused() {
    let f = fx(say()).await;
    // Words from before the item was ready say nothing about it.
    let mut rx = f.core.subscribe();
    start_task(&f.core, 3).await;
    until(&mut rx, "s1", AgentStatus::Idle).await;
    let mut lines = vec![refused(settle(&f, "s2", Settle::Keep).await)];
    lead_hears(&f, "keep whatever comes", MessageFrom::Person).await;
    let lead = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&lead, "w", "x", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, "s2", AgentStatus::Idle).await;
    f.wt.put(&worker.worktree, "b.rs", "new\n");
    let asked = f
        .core
        .request_review(&caller("s2", ToolRole::Worker), None, "done")
        .await;
    assert!(asked.is_ok(), "{asked:?}");
    lines.push(refused(settle(&f, "s2", Settle::Keep).await));
    // The lead's own words, and Ovra's, are not the person's.
    lead_hears(&f, "keep it", MessageFrom::Coordinator).await;
    lines.push(refused(settle(&f, "s2", Settle::Keep).await));
    lead_hears(&f, "keep it", MessageFrom::Ovra).await;
    lines.push(refused(settle(&f, "s2", Settle::Keep).await));
    // Nor a part's call, nor another task's part.
    lead_hears(&f, "keep it", MessageFrom::Person).await;
    let part = caller("s2", ToolRole::Worker);
    lines.push(refused(
        f.core
            .settle_review(&part, &[sid("s2")], Settle::Keep)
            .await,
    ));
    start_task(&f.core, 3).await;
    until(&mut rx, "s3", AgentStatus::Idle).await;
    let other = caller("s3", ToolRole::Coordinator);
    let theirs = f.core.spawn_agent(&other, "v", "y", false).await;
    let theirs = theirs.unwrap_or_else(|e| panic!("{e}"));
    lines.push(refused(settle(&f, &theirs.session.0, Settle::Keep).await));
    // The person's words still stand after the refusals.
    assert!(settle(&f, "s2", Settle::Keep).await.is_ok());
    insta::assert_snapshot!(lines.join("\n"), @r"
    Forbidden: only the person's own words in this conversation let you keep or discard a part's work, and none came after it was ready; ask the person
    Forbidden: w: its work was ready only after the person's latest words; ask them about it
    Forbidden: w: its work was ready only after the person's latest words; ask them about it
    Forbidden: w: its work was ready only after the person's latest words; ask them about it
    Forbidden: only the task's coordinator settles reviews
    NotFound: part s4 in this task not found
    ");
}

#[tokio::test]
async fn words_from_the_phone_settle_nothing() {
    let f = fx(say()).await;
    ready(&f).await;
    let mut rx = f.core.subscribe();
    let send = json!({"method": "agents.send", "params": {"session": "s1", "text": "discard w"}});
    let request = serde_json::from_value(send).unwrap_or_else(|e| panic!("{e}"));
    let phone = f.core.connect_phone("Pixel");
    assert!(phone.handle(request).await.is_ok());
    until(&mut rx, "s1", AgentStatus::Idle).await;
    insta::assert_snapshot!(refused(settle(&f, "s2", Settle::Discard).await), @"Forbidden: the person's latest words came from their phone, where Keep and Discard are not allowed; ask them to decide on the computer");
    assert_eq!(reviews(&f.core).await[0].state, ReviewState::Open);
}

#[tokio::test]
async fn what_the_person_must_settle_stays_theirs() {
    // Kept, a file the project changed too, in the same lines; protected
    // files, whatever the lead does.
    let cases = [
        ("a.rs", "two\n", Settle::Keep),
        (".claude/settings.json", "{}\n", Settle::Discard),
    ];
    let mut lines = Vec::new();
    for (path, text, how) in cases {
        let f = fx(say()).await;
        let copy = ready(&f).await;
        f.wt.put(&copy, path, text);
        f.wt.put(ROOT, "a.rs", "mine\n");
        lead_hears(&f, "settle w", MessageFrom::Person).await;
        lines.push(refused(settle(&f, "s2", how).await));
        assert_eq!(reviews(&f.core).await[0].state, ReviewState::Open);
    }
    insta::assert_snapshot!(lines.join("\n"), @r"
    Forbidden: w: files it changed changed in the project too; the person settles that in Review
    Forbidden: w: it changes protected files; the person decides on those in Review
    ");
}
