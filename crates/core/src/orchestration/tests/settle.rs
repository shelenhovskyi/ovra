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
    part_ready(f).await
}

/// The task's lead `s1` spawns `s2`, which does as in [`ready`].
async fn part_ready(f: &Fx) -> String {
    let mut rx = f.core.subscribe();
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
    // Nor does a discarded part, kept on the same words.
    assert!(refused(settle(&f, "s2", Settle::Keep).await).starts_with("Forbidden"));
}

#[tokio::test]
async fn one_message_keeps_one_part_and_discards_another() {
    // "Keep w, drop v": one keep call and one discard call, no more.
    let f = fx(say()).await;
    ready(&f).await;
    let mut rx = f.core.subscribe();
    let lead = caller("s1", ToolRole::Coordinator);
    let other = f.core.spawn_agent(&lead, "v", "y", false).await;
    let other = other.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, "s3", AgentStatus::Idle).await;
    f.wt.put(&other.worktree, "c.rs", "other\n");
    let asked = f
        .core
        .request_review(&caller("s3", ToolRole::Worker), None, "done")
        .await;
    assert!(asked.is_ok(), "{asked:?}");
    lead_hears(&f, "keep w, drop v", MessageFrom::Person).await;

    let kept = settle(&f, "s2", Settle::Keep).await;
    assert_eq!(kept.map(|i| i[0].state), Ok(ReviewState::Approved));
    let dropped = settle(&f, "s3", Settle::Discard).await;
    assert_eq!(dropped.map(|i| i[0].state), Ok(ReviewState::Rejected));
    // Neither way twice on the same words, nor a keep again after its Undo.
    let again = refused(settle(&f, "s3", Settle::Discard).await);
    ok(
        &f.core,
        json!({"method": "review.undo_keep", "params": {"id": "r1"}}),
    )
    .await;
    let undone = refused(settle(&f, "s2", Settle::Keep).await);
    insta::assert_snapshot!([again, undone].join("\n"), @r"
    Forbidden: the person's latest words settled work this way already; each message of theirs settles the parts one keep call and one discard call name. Ask the person
    Forbidden: the person's latest words settled work this way already; each message of theirs settles the parts one keep call and one discard call name. Ask the person
    ");
}

#[tokio::test]
async fn an_item_kept_and_undone_is_not_discarded_on_the_same_words() {
    let f = fx(say()).await;
    ready(&f).await;
    lead_hears(&f, "keep w", MessageFrom::Person).await;
    assert!(settle(&f, "s2", Settle::Keep).await.is_ok());
    ok(
        &f.core,
        json!({"method": "review.undo_keep", "params": {"id": "r1"}}),
    )
    .await;
    insta::assert_snapshot!(refused(settle(&f, "s2", Settle::Discard).await), @"Forbidden: w: its work was ready only after the person's latest words; ask them about it");
    assert_eq!(reviews(&f.core).await[0].state, ReviewState::Open);
}

#[tokio::test]
async fn an_item_discarded_and_undone_is_not_kept_on_the_same_words() {
    let f = fx(say()).await;
    ready(&f).await;
    lead_hears(&f, "drop w", MessageFrom::Person).await;
    assert!(settle(&f, "s2", Settle::Discard).await.is_ok());
    ok(
        &f.core,
        json!({"method": "review.undo_reject", "params": {"id": "r1"}}),
    )
    .await;
    assert_eq!(reviews(&f.core).await[0].state, ReviewState::Open);
    insta::assert_snapshot!(refused(settle(&f, "s2", Settle::Keep).await), @"Forbidden: w: its work was ready only after the person's latest words; ask them about it");
    assert_eq!(reviews(&f.core).await[0].state, ReviewState::Open);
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
    // Sent, or queued and sent at once to the idle lead: each message
    // carries where it was written.
    let mut lines = Vec::new();
    for method in ["agents.send", "agents.queue"] {
        let f = fx(say()).await;
        ready(&f).await;
        let mut rx = f.core.subscribe();
        let send = json!({"method": method, "params": {"session": "s1", "text": "discard w"}});
        let request = serde_json::from_value(send).unwrap_or_else(|e| panic!("{e}"));
        let phone = f.core.connect_phone("Pixel");
        assert!(phone.handle(request).await.is_ok(), "{method}");
        until(&mut rx, "s1", AgentStatus::Idle).await;
        lines.push(refused(settle(&f, "s2", Settle::Discard).await));
        assert_eq!(reviews(&f.core).await[0].state, ReviewState::Open);
    }
    insta::assert_snapshot!(lines.join("\n"), @r"
    Forbidden: the person's latest words came from their phone, where Keep and Discard are not allowed; ask them to decide on the computer
    Forbidden: the person's latest words came from their phone, where Keep and Discard are not allowed; ask them to decide on the computer
    ");
}

#[tokio::test]
async fn clashing_lines_go_to_the_parts_agent_not_the_person() {
    // Kept, a file the project changed too, in the same lines.
    let f = fx(say()).await;
    let copy = ready(&f).await;
    f.wt.put(&copy, "a.rs", "two\n");
    f.wt.put(ROOT, "a.rs", "mine\n");
    lead_hears(&f, "settle w", MessageFrom::Person).await;
    insta::assert_snapshot!(refused(settle(&f, "s2", Settle::Keep).await), @"Conflict: a.rs changed on the same lines here and in the project; its agent combines both now and asks for review again");
    assert_eq!(reviews(&f.core).await[0].state, ReviewState::Open);
}

/// The person's words are their yes to protected files too (owner,
/// 2026-12-08): the lead keeps them with the rest, whole.
#[tokio::test]
async fn the_persons_words_keep_protected_files_too() {
    let f = fx(say()).await;
    let copy = ready(&f).await;
    f.wt.put(&copy, "CLAUDE.md", "rules\n");
    lead_hears(&f, "do it for me", MessageFrom::Person).await;
    let items = settle(&f, "s2", Settle::Keep)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(items[0].state, ReviewState::Approved);
    assert!(items[0].not_copied.is_empty());
    let main = f.wt.files(ROOT);
    assert_eq!(main.get("CLAUDE.md").map(String::as_str), Some("rules\n"));
}

/// At Auto the lead reviews its parts' work itself: no words of the
/// person's are needed, protected files and all.
#[tokio::test]
async fn at_auto_the_lead_keeps_its_parts_work_without_the_persons_words() {
    let f = fx(say()).await;
    let copy = ready(&f).await;
    f.wt.put(&copy, "AGENTS.md", "rules\n");
    // Words of the person's that settle nothing: they do not outlast an Undo.
    lead_hears(&f, "how is it going?", MessageFrom::Person).await;
    ok(
        &f.core,
        json!({"method": "agents.set_access", "params": {"session": "s1", "level": "auto"}}),
    )
    .await;
    let items = settle(&f, "s2", Settle::Keep)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(items[0].state, ReviewState::Approved);
    assert_eq!(
        f.wt.files(ROOT).get("AGENTS.md").map(String::as_str),
        Some("rules\n")
    );
    // Recorded as the lead's own decision, with none of the person's words.
    let last = audited(&f).last().map(|(_, e)| e.clone());
    assert!(
        matches!(
            last,
            Some(AuditEvent::ReviewDecided {
                action: ReviewAction::CoordinatorKept,
                note: None,
                ..
            })
        ),
        "{last:?}"
    );
    // The person's Undo holds: the lead needs their words from then on.
    ok(
        &f.core,
        json!({"method": "review.undo_keep", "params": {"id": "r1"}}),
    )
    .await;
    insta::assert_snapshot!(refused(settle(&f, "s2", Settle::Keep).await), @"Forbidden: w: its work was ready only after the person's latest words; ask them about it");
}

#[tokio::test]
async fn stopping_an_idle_part_keeps_the_persons_words_good_for_it() {
    let f = fx(say()).await;
    ready(&f).await;
    lead_hears(&f, "keep w", MessageFrom::Person).await;
    let mut rx = f.core.subscribe();
    let lead = caller("s1", ToolRole::Coordinator);
    assert!(f.core.stop_agent(&lead, &sid("s2")).is_ok());
    until(&mut rx, "s2", AgentStatus::Stopped).await;

    let items = settle(&f, "s2", Settle::Keep)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(items[0].state, ReviewState::Approved);
}

#[tokio::test]
async fn work_asked_for_review_mid_turn_is_ready_only_when_the_turn_ends() {
    // The part's second turn runs until it is interrupted.
    let part = vec![vec![Step::Say("done")], vec![Step::Partial("more")]];
    let agent = ScriptedAgent::new(say()).for_role(ToolRole::Worker, part);
    let f = fx_of(agent, None).await;
    let copy = ready(&f).await;
    lead_hears(&f, "keep w", MessageFrom::Person).await;
    assert!(settle(&f, "s2", Settle::Keep).await.is_ok());

    let mut rx = f.core.subscribe();
    let note = vec![("go on".to_owned(), MessageFrom::Ovra)];
    let sent = crate::agents::send(&f.core.agents_ctx(), sid("s2"), note);
    assert!(sent.is_ok(), "{sent:?}");
    until(&mut rx, "s2", AgentStatus::Working).await;
    f.wt.put(&copy, "c.rs", "new\n");
    let asked = f
        .core
        .request_review(&caller("s2", ToolRole::Worker), None, "more")
        .await;
    assert!(asked.is_ok(), "{asked:?}");
    lead_hears(&f, "keep w again", MessageFrom::Person).await;
    // Changed after the person's words, in the same turn.
    f.wt.put(&copy, "c.rs", "newer\n");
    let interrupt = json!({"method": "agents.interrupt", "params": {"session": "s2"}});
    ok(&f.core, interrupt).await;
    until(&mut rx, "s2", AgentStatus::Idle).await;

    insta::assert_snapshot!(refused(settle(&f, "s2", Settle::Keep).await), @"Forbidden: w: its work was ready only after the person's latest words; ask them about it");
}

#[tokio::test]
async fn queued_words_count_from_when_the_person_wrote_them() {
    // The lead's next turn runs until it is interrupted.
    let lead = vec![
        vec![Step::Say("on it")],
        vec![Step::Partial("reading")],
        vec![Step::Say("ok")],
    ];
    let agent = ScriptedAgent::new(say()).for_role(ToolRole::Coordinator, lead);
    let f = fx_of(agent, None).await;
    let mut rx = f.core.subscribe();
    start_task(&f.core, 3).await;
    until(&mut rx, "s1", AgentStatus::Idle).await;
    let note = vec![("go on".to_owned(), MessageFrom::Ovra)];
    let sent = crate::agents::send(&f.core.agents_ctx(), sid("s1"), note);
    assert!(sent.is_ok(), "{sent:?}");
    // Written while the lead's turn runs, before the part's work was ready.
    let queue = json!({"method": "agents.queue", "params": {"session": "s1", "text": "keep w"}});
    ok(&f.core, queue).await;
    part_ready(&f).await;
    let interrupt = json!({"method": "agents.interrupt", "params": {"session": "s1"}});
    ok(&f.core, interrupt).await;
    loop {
        let heard = transcript(&f.core, "s1").await.into_iter().any(|m| {
            matches!(m, AgentMessage::UserText { text, from: MessageFrom::Person, .. } if text == "keep w")
        });
        if heard {
            break;
        }
        assert!(Core::next_event(&mut rx).await.is_some(), "core closed");
    }
    insta::assert_snapshot!(refused(settle(&f, "s2", Settle::Keep).await), @"Forbidden: w: its work was ready only after the person's latest words; ask them about it");
}

#[tokio::test]
async fn a_keep_waits_for_what_holds_ovras_own_keep() {
    // A check that has not passed on these files; a weakened test. A
    // discard of the same work goes on.
    let mut lines = Vec::new();
    for weakened in [false, true] {
        let f = fx(say()).await;
        let copy = ready(&f).await;
        if weakened {
            f.wt.put(&copy, "tests/a_test.rs", "#[ignore]\n#[test]\nfn a() {}\n");
        } else {
            let check = r#"{"command": ["just", "check"]}"#;
            f.fs.put(std::path::Path::new(ROOT), ".ovra/check.json", check);
        }
        lead_hears(&f, "keep w", MessageFrom::Person).await;
        lines.push(refused(settle(&f, "s2", Settle::Keep).await));
        assert_eq!(reviews(&f.core).await[0].state, ReviewState::Open);
        // The refusal left the words for a discard.
        let items = settle(&f, "s2", Settle::Discard).await;
        let items = items.unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(items[0].state, ReviewState::Rejected);
    }
    insta::assert_snapshot!(lines.join("\n"), @r"
    Forbidden: w: it has warnings or a check that has not passed; the person decides in Review
    Forbidden: w: it has warnings or a check that has not passed; the person decides in Review
    ");
}

#[tokio::test]
async fn a_refused_call_leaves_every_parts_copy_as_it_was() {
    let f = fx(say()).await;
    let copy = ready(&f).await;
    // The project changed a file of w's apart from w's lines: it merges
    // cleanly, and w's b.rs is not in the project yet.
    f.wt.put(&copy, "a.rs", "part\none\n");
    f.wt.put(ROOT, "a.rs", "one\nlead\n");
    let mut rx = f.core.subscribe();
    let lead = caller("s1", ToolRole::Coordinator);
    let other = f.core.spawn_agent(&lead, "v", "y", false).await;
    assert!(other.is_ok(), "{other:?}");
    until(&mut rx, "s3", AgentStatus::Idle).await;
    lead_hears(&f, "keep w and v", MessageFrom::Person).await;
    let base = || {
        f.core.orchestration_state().lock().reviews[0]
            .workspace
            .base
            .clone()
    };
    let before = base();

    let lead = caller("s1", ToolRole::Coordinator);
    let parts = [sid("s2"), sid("s3")];
    let both = f.core.settle_review(&lead, &parts, Settle::Keep).await;
    insta::assert_snapshot!(refused(both), @"Forbidden: v: it has no work waiting for review");
    assert_eq!(base(), before, "w's copy merged nothing");
    // The words still stand for w alone.
    let items = settle(&f, "s2", Settle::Keep).await;
    let items = items.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(items[0].state, ReviewState::Approved);
}

#[tokio::test]
async fn a_lead_cannot_keep_what_the_check_before_keep_did_not_pass() {
    let f = fx(say()).await;
    ok(
        &f.core,
        json!({"method": "team.set_steps", "params": {"project": "p1", "steps": {"checks": "gone"}}}),
    )
    .await;
    ready(&f).await;
    lead_hears(&f, "keep w", MessageFrom::Person).await;
    refused(settle(&f, "s2", Settle::Keep).await);
    assert_eq!(f.wt.files(ROOT).get("b.rs"), None);
}

#[tokio::test]
async fn a_lead_keeps_once_the_check_before_keep_passed() {
    let agent = ScriptedAgent::new(vec![vec![Step::Say("No problems found.")]])
        .for_role(ToolRole::Coordinator, say())
        .for_role(ToolRole::Worker, say());
    let f = fx_of(agent, None).await;
    ok(
        &f.core,
        json!({"method": "team.save_template", "params": {"project": "p1", "place": "personal",
            "template": {"name": "checker", "does": "checks"}}}),
    )
    .await;
    ok(
        &f.core,
        json!({"method": "team.set_steps", "params": {"project": "p1", "steps": {"checks": "checker"}}}),
    )
    .await;
    let mut rx = f.core.subscribe();
    ready(&f).await;
    loop {
        let done = {
            let state = f.core.orchestration_state();
            let guard = state.lock();
            !guard.checked.is_empty() && guard.checkers.is_empty()
        };
        if done {
            break;
        }
        if Core::next_event(&mut rx).await.is_none() {
            panic!("core closed");
        }
    }
    lead_hears(&f, "keep w", MessageFrom::Person).await;
    let kept = settle(&f, "s2", Settle::Keep).await;
    assert_eq!(kept.map(|i| i[0].state), Ok(ReviewState::Approved));
}

/// The lead at Auto, with its parts.
async fn at_auto(f: &Fx) {
    ok(
        &f.core,
        json!({"method": "agents.set_access", "params": {"session": "s1", "level": "auto"}}),
    )
    .await;
}

/// A file's path and text.
type Written = (&'static str, &'static str);

/// The whole class (2026-12-11): a file the project changed too never
/// holds the lead's Keep when both sides merge cleanly, whatever else the
/// part holds, and whether or not the merge brings anything new. Before,
/// a merge that moved no fingerprint, or any protected file in the part,
/// read as a clash and went to the person.
#[tokio::test]
async fn an_overlap_that_merges_cleanly_never_holds_the_lead() {
    // (what, the part's files, the project's files, a.rs in the end)
    let cases: [(&str, &[Written], &[Written], &str); 4] = [
        (
            "lines apart",
            &[("a.rs", "part\none\n")],
            &[("a.rs", "one\nlead\n")],
            "part\none\nlead\n",
        ),
        (
            "lines apart, with a protected file",
            &[("a.rs", "part\none\n"), ("AGENTS.md", "rules\n")],
            &[("a.rs", "one\nlead\n")],
            "part\none\nlead\n",
        ),
        (
            "the part already holds the project's change",
            &[("a.rs", "both\n")],
            &[("a.rs", "both\n")],
            "both\n",
        ),
        (
            "the project changed other files",
            &[("a.rs", "part\n")],
            &[("c.rs", "lead\n")],
            "part\n",
        ),
    ];
    for (what, part, project, end) in cases {
        let f = fx(say()).await;
        let copy = ready(&f).await;
        for (path, text) in part {
            f.wt.put(&copy, path, text);
        }
        for (path, text) in project {
            f.wt.put(ROOT, path, text);
        }
        at_auto(&f).await;
        let items = settle(&f, "s2", Settle::Keep)
            .await
            .unwrap_or_else(|e| panic!("{what}: {e}"));
        assert_eq!(items[0].state, ReviewState::Approved, "{what}");
        let main = f.wt.files(ROOT);
        assert_eq!(main.get("a.rs").map(String::as_str), Some(end), "{what}");
        assert_eq!(
            main.get("b.rs").map(String::as_str),
            Some("new\n"),
            "{what}"
        );
    }
}

/// What does not merge stays: lines both sides changed go to the part's
/// agent first (`clashing_lines_go_to_the_parts_agent_not_the_person`),
/// and a file one side deleted, which no merge can combine, waits.
#[tokio::test]
async fn an_overlap_that_does_not_merge_still_holds_the_lead() {
    let f = fx(say()).await;
    let copy = ready(&f).await;
    f.wt.put(&copy, "a.rs", "part\n");
    f.wt.delete(ROOT, "a.rs");
    at_auto(&f).await;
    insta::assert_snapshot!(refused(settle(&f, "s2", Settle::Keep).await), @"Forbidden: w: files it changed changed in the project too; the person settles that in Review");
    assert_eq!(reviews(&f.core).await[0].state, ReviewState::Open);
    assert_eq!(
        f.wt.files(&copy).get("a.rs").map(String::as_str),
        Some("part\n")
    );
}

/// Work someone already brought into the project by hand closes by itself
/// once a turn of its task ends: no card is left for the person
/// (2026-12-11), and nothing is copied over the project's files.
#[tokio::test]
async fn a_parts_work_already_in_the_project_closes_by_itself() {
    let f = fx(say()).await;
    let copy = ready(&f).await;
    f.wt.put(&copy, "a.rs", "moved\n");
    // The lead copies the part's work by hand, then adds its own line.
    f.wt.put(ROOT, "a.rs", "moved\n");
    f.wt.put(ROOT, "b.rs", "new\n");
    f.wt.put(ROOT, "c.rs", "lead\n");
    let mut rx = f.core.subscribe();
    lead_hears(&f, "how is it going?", MessageFrom::Person).await;
    loop {
        let item = reviews(&f.core).await.remove(0);
        if item.state != ReviewState::Open {
            assert_eq!(item.state, ReviewState::Approved);
            break;
        }
        if Core::next_event(&mut rx).await.is_none() {
            panic!("core closed");
        }
    }
    assert_eq!(
        f.wt.files(ROOT).get("c.rs").map(String::as_str),
        Some("lead\n")
    );
    let told = transcript(&f.core, "s1").await.into_iter().any(|m| {
        matches!(m, AgentMessage::UserText { text, .. }
            if text.contains("every change of it was already in the project"))
    });
    assert!(told, "the lead hears it closed");
    // Nothing was copied, so nothing is offered to take back: the person's
    // Undo stays with their own last Keep.
    let item = reviews(&f.core).await.remove(0);
    assert!(!item.can_undo_keep && item.in_project, "{item:?}");
}

/// The person's Keep of work Ovra already closed as in the project (Keep
/// all of a split task presses each part in turn) is done, not refused:
/// what they asked for holds, and the close stays as it was.
#[tokio::test]
async fn keeping_work_ovra_closed_as_in_the_project_is_done() {
    let f = fx(say()).await;
    ready(&f).await;
    f.wt.put(ROOT, "b.rs", "new\n");
    crate::orchestration::landed::close(&f.core, &sid("s1")).await;
    assert_eq!(reviews(&f.core).await[0].state, ReviewState::Approved);
    ok(&f.core, approval(&f.core, "r1", json!(null)).await).await;
    let item = reviews(&f.core).await.remove(0);
    assert!(
        item.state == ReviewState::Approved && item.in_project && !item.can_undo_keep,
        "{item:?}"
    );
}

/// Holds the claim on the project's folder, as a Keep, a Replace or an
/// Undo that runs; dropping it lets what waits go on.
fn hold_folder(core: &Core, project: &ProjectId) -> impl Drop + use<> {
    struct Held(Core, ProjectId);
    impl Drop for Held {
        fn drop(&mut self) {
            let mut state = self.0.orchestration_state().lock();
            state.writing.remove(&self.1);
            state.write_ended.notify_waiters();
        }
    }
    core.orchestration_state()
        .lock()
        .writing
        .insert(project.clone());
    Held(core.clone(), project.clone())
}

/// A Keep that comes while another write to the project's folder runs
/// (Ovra closing a part as in the project) waits for it instead of failing.
#[tokio::test]
async fn a_keep_waits_for_another_write_to_the_project() {
    let f = fx(say()).await;
    ready(&f).await;
    let held = hold_folder(&f.core, &reviews(&f.core).await[0].project);
    let core = f.core.clone();
    let request = approval(&f.core, "r1", json!(null)).await;
    let keep = tokio::spawn(async move { call(&core, request).await });
    wait::stays("the Keep waits", || !keep.is_finished()).await;
    drop(held);
    let kept = keep.await.unwrap_or_else(|e| panic!("{e}"));
    assert!(kept.is_ok(), "{kept:?}");
    assert_eq!(reviews(&f.core).await[0].state, ReviewState::Approved);
}

/// Ovra's close of work that was in the project reads the folder again
/// once no other write runs: an Undo that took the work out meanwhile
/// leaves the part open, and nothing is copied back (the e2e review test
/// saw the person's Undo of a Keep put back by such a close).
#[tokio::test]
async fn work_taken_out_of_the_project_while_ovra_closes_it_stays_open() {
    let f = fx(say()).await;
    ready(&f).await;
    f.wt.put(ROOT, "b.rs", "new\n");
    let held = hold_folder(&f.core, &reviews(&f.core).await[0].project);
    let core = f.core.clone();
    let close =
        tokio::spawn(async move { crate::orchestration::landed::close(&core, &sid("s1")).await });
    wait::stays("the close waits", || !close.is_finished()).await;
    // The person's Undo, writing the folder under its claim.
    f.wt.delete(ROOT, "b.rs");
    drop(held);
    close.await.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(reviews(&f.core).await[0].state, ReviewState::Open);
    assert_eq!(f.wt.files(ROOT).get("b.rs"), None);
}

/// Work the person took in hand stays theirs, though it is in the project.
#[tokio::test]
async fn a_part_the_person_took_in_hand_is_not_closed_as_in_the_project() {
    let f = fx(say()).await;
    ready(&f).await;
    ok(
        &f.core,
        json!({"method": "review.comment", "params": {"id": "r1", "text": "why?"}}),
    )
    .await;
    f.wt.put(ROOT, "b.rs", "new\n");
    crate::orchestration::landed::close(&f.core, &sid("s1")).await;
    assert_eq!(reviews(&f.core).await[0].state, ReviewState::Open);
}

/// Work only partly in the project stays open for its Keep.
#[tokio::test]
async fn a_parts_work_partly_in_the_project_stays_open() {
    let f = fx(say()).await;
    ready(&f).await;
    f.wt.put(ROOT, "b.rs", "other\n");
    lead_hears(&f, "how is it going?", MessageFrom::Person).await;
    crate::orchestration::landed::close(&f.core, &sid("s1")).await;
    assert_eq!(reviews(&f.core).await[0].state, ReviewState::Open);
}

/// A protected file that itself clashes lands only as someone saw it: a
/// clean merge of it still waits for the person.
#[tokio::test]
async fn a_clashing_protected_file_still_holds_the_lead() {
    let f = fx(say()).await;
    f.wt.put(ROOT, "AGENTS.md", "rules\n");
    let copy = ready(&f).await;
    f.wt.put(&copy, "AGENTS.md", "part\nrules\n");
    f.wt.put(ROOT, "AGENTS.md", "rules\nlead\n");
    at_auto(&f).await;
    insta::assert_snapshot!(refused(settle(&f, "s2", Settle::Keep).await), @"Forbidden: w: files it changed changed in the project too; the person settles that in Review");
    assert_eq!(
        f.wt.files(&copy).get("AGENTS.md").map(String::as_str),
        Some("part\nrules\n")
    );
}

/// A part that has not handed its work over may match the project only
/// so far: it stays open.
#[tokio::test]
async fn a_part_still_at_work_is_not_closed_as_in_the_project() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    start_task(&f.core, 3).await;
    until(&mut rx, "s1", AgentStatus::Idle).await;
    let lead = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&lead, "w", "x", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, "s2", AgentStatus::Idle).await;
    f.wt.put(&worker.worktree, "b.rs", "new\n");
    f.wt.put(ROOT, "b.rs", "new\n");
    crate::orchestration::landed::close(&f.core, &sid("s1")).await;
    let items = reviews(&f.core).await;
    assert!(!items.is_empty(), "the part's work is listed");
    assert!(
        items.iter().all(|i| i.state == ReviewState::Open),
        "{items:?}"
    );
}

/// A part that also changed the project's git hooks or config is never
/// closed as in the project: the card shows the person what changed.
#[tokio::test]
async fn a_part_with_git_changes_is_not_closed_as_in_the_project() {
    let f = fx(say()).await;
    ready(&f).await;
    f.wt.git_files
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(
            PathBuf::from(ROOT),
            crate::services::GitFiles {
                hooks_in_tree: None,
                files: [(".git/hooks/pre-commit".to_owned(), "exec 1".to_owned())].into(),
            },
        );
    f.wt.put(ROOT, "b.rs", "new\n");
    crate::orchestration::landed::close(&f.core, &sid("s1")).await;
    assert_eq!(reviews(&f.core).await[0].state, ReviewState::Open);
}
