//! Merging the task's pull request (`merge_pr`): the person's Merge, the
//! merge agreement, a merge the server finishes later.

use super::*;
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
    super::super::ready(&f.core, &task).await;
    runs_then_passes(f).await;
    lock(&f.forge.pushed)[0].1.clone()
}

/// The server runs the checks of the head (Ovra sees them running), then
/// they pass and it is mergeable.
async fn runs_then_passes(f: &Fx) {
    server(f, |p| p.checks = vec![ran(CheckState::Pending)]);
    refresh(f).await;
    server(f, |p| {
        p.merge_state = Some("CLEAN".into());
        p.checks = vec![ran(CheckState::Passed)];
    });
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
    let entry = super::super::review::find(&f.core, &now.id).unwrap_or_else(|e| panic!("{e}"));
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
    let cases: [(&str, Set); 10] = [
        // Read before ready's run registered: no checks yet.
        ("no checks yet", |p| p.checks = Vec::new()),
        // The draft-time runs that `if: draft == false` skipped.
        ("all skipped", |p| p.checks = vec![ran(CheckState::Skipped)]),
        // A bot's status passed while the gated tests were skipped.
        ("passed and skipped", |p| {
            p.checks = vec![ran(CheckState::Passed), ran(CheckState::Skipped)];
        }),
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
    super::super::works_again(&f.core, &task);
    refresh(&f).await;
    assert!(lock(&f.forge.merges).is_empty());
    // Settled done again: it merges.
    super::super::ready(&f.core, &task).await;
    runs_then_passes(&f).await;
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
    let landed = super::super::review::find(&f.core, &landed).unwrap_or_else(|e| panic!("{e}"));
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
    super::super::ready(&f.core, &task).await;
    runs_then_passes(&f).await;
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

/// One of Ovra's questions for the person on the task's board.
#[derive(Debug)]
struct Asked {
    id: String,
    text: String,
    options: Vec<String>,
    recommended: Option<usize>,
    must_answer: bool,
    answered: bool,
}

fn ovras_questions(core: &Core) -> Vec<Asked> {
    use crate::protocol::board::{Author, EntryBody};
    use crate::protocol::projects::ProjectId;
    use crate::services::{ToolCaller, ToolRole};
    let boss = ToolCaller {
        session: SessionId("s1".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Coordinator,
    };
    let (entries, _) = core.board_read(&boss, 0).unwrap_or_else(|e| panic!("{e}"));
    let answered = |id: &crate::protocol::board::EntryId| {
        entries
            .iter()
            .any(|e| matches!(&e.body, EntryBody::Answer { question, .. } if question == id))
    };
    entries
        .iter()
        .filter(|e| e.author == Author::Ovra)
        .filter_map(|e| match &e.body {
            EntryBody::Question { text, choices, .. } => Some(Asked {
                id: e.id.0.clone(),
                text: text.clone(),
                options: choices.options.clone(),
                recommended: choices.recommended,
                must_answer: choices.must_answer,
                answered: answered(&e.id),
            }),
            _ => None,
        })
        .collect()
}

/// The person's answer to the merge question, from `by`.
fn answer_how(
    f: &Fx,
    question: &str,
    text: &str,
    by: &crate::protocol::audit::DecidedBy,
) -> Result<Response, ProtocolError> {
    let request = serde_json::from_value(json!({
        "method": "board.answer",
        "params": {"task": "t1", "question": question, "text": text}
    }))
    .unwrap_or_else(|e| panic!("{e}"));
    crate::orchestration::board(&f.core, request, by)
}

fn merge_rule(f: &Fx) -> Option<crate::protocol::team::MergeRule> {
    let p1 = crate::protocol::projects::ProjectId("p1".into());
    let settings = f.core.project_store().agent_settings();
    settings
        .ok()
        .and_then(|s| s.more.get(&p1).and_then(|m| m.merge))
}

const HOW: &str = "How should I merge pull requests here?";
const RECOMMENDED: &str = "Merge when checks pass, ask me only for big or risky ones";

#[tokio::test(start_paused = true)]
async fn without_an_agreement_the_person_is_asked_once_how_to_merge() {
    let f = fx("pull_request").await;
    ready_and_green(&f).await;
    refresh(&f).await;
    refresh(&f).await;
    let asked = ovras_questions(&f.core);
    let options = vec![
        RECOMMENDED.to_owned(),
        "Always ask me before merging".to_owned(),
        "Merge everything that passes".to_owned(),
    ];
    assert_eq!(asked.len(), 1, "{asked:?}");
    let asked = &asked[0];
    assert_eq!(
        (asked.text.as_str(), &asked.options, asked.recommended),
        (HOW, &options, Some(0))
    );
    assert!(asked.must_answer && !asked.answered);
}

#[tokio::test(start_paused = true)]
async fn the_persons_pick_sets_the_agreement_and_the_green_pull_request_merges_soon() {
    let f = fx("pull_request").await;
    ready_and_green(&f).await;
    refresh(&f).await;
    // Long enough that the pull request is polled only every five minutes.
    tokio::time::sleep(std::time::Duration::from_secs(31 * 60)).await;
    let question = ovras_questions(&f.core)[0].id.clone();
    let computer = crate::protocol::audit::DecidedBy::Person;
    assert!(answer_how(&f, &question, RECOMMENDED, &computer).is_ok());
    assert_eq!(
        merge_rule(&f),
        Some(crate::protocol::team::MergeRule::UnlessRisky)
    );
    // Followed again from now: no slow poll, no Refresh.
    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
    assert_eq!(lock(&f.forge.merges).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_persons_own_words_leave_merging_to_their_press_and_are_not_asked_again() {
    let f = fx("pull_request").await;
    ready_and_green(&f).await;
    refresh(&f).await;
    let question = ovras_questions(&f.core)[0].id.clone();
    let computer = crate::protocol::audit::DecidedBy::Person;
    let words = "merge them yourself when it is only docs";
    assert!(answer_how(&f, &question, words, &computer).is_ok());
    assert_eq!(merge_rule(&f), Some(crate::protocol::team::MergeRule::Ask));
    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
    refresh(&f).await;
    assert!(lock(&f.forge.merges).is_empty());
    assert_eq!(ovras_questions(&f.core).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_phone_cannot_answer_how_to_merge() {
    let f = fx("pull_request").await;
    ready_and_green(&f).await;
    refresh(&f).await;
    let question = ovras_questions(&f.core)[0].id.clone();
    let phone = crate::protocol::audit::DecidedBy::Phone {
        device: "Pixel".into(),
    };
    let refused = answer_how(&f, &question, RECOMMENDED, &phone);
    assert_eq!(code(refused), Some(ErrorCode::Forbidden));
    assert_eq!(merge_rule(&f), None);
    assert!(!ovras_questions(&f.core)[0].answered);
}

#[tokio::test(start_paused = true)]
async fn a_merge_setting_chosen_elsewhere_settles_the_waiting_question() {
    let f = fx("pull_request").await;
    ready_and_green(&f).await;
    refresh(&f).await;
    agree(&f, "ask").await;
    let asked = ovras_questions(&f.core);
    assert_eq!(asked.len(), 1);
    assert!(asked[0].answered, "{asked:?}");
    let said = "Answered: the project's merge setting was chosen elsewhere.";
    assert!(answers_by_ovra(&f.core).contains(&said.to_owned()));
    assert_eq!(merge_rule(&f), Some(crate::protocol::team::MergeRule::Ask));
}

/// Ovra's answers on the task's board.
fn answers_by_ovra(core: &Core) -> Vec<String> {
    use crate::protocol::board::{Author, EntryBody};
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
        .filter(|e| e.author == Author::Ovra)
        .filter_map(|e| match e.body {
            EntryBody::Answer { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

/// The person's words in the Coordinator conversation, routed to the
/// merge question.
fn words_to_how(
    f: &Fx,
    question: &str,
    words: &str,
    source: super::super::super::board::Source,
) -> Result<(), ProtocolError> {
    let task = crate::protocol::orchestration::TaskId("t1".into());
    let question = crate::protocol::board::EntryId(question.into());
    super::super::super::board::answer_in_words(&f.core, &task, &question, words, source)
}

#[tokio::test(start_paused = true)]
async fn words_in_the_coordinator_conversation_answer_how_to_merge_too() {
    let f = fx("pull_request").await;
    ready_and_green(&f).await;
    refresh(&f).await;
    let question = ovras_questions(&f.core)[0].id.clone();
    let computer = super::super::super::board::Source::Computer;
    assert!(words_to_how(&f, &question, "Merge everything that passes", computer).is_ok());
    assert_eq!(
        merge_rule(&f),
        Some(crate::protocol::team::MergeRule::WhenGreen)
    );
    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
    refresh(&f).await;
    assert_eq!(ovras_questions(&f.core).len(), 1);
    assert_eq!(lock(&f.forge.merges).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn words_from_the_phone_or_another_coordinator_do_not_answer_how_to_merge() {
    use super::super::super::board::Source;
    let f = fx("pull_request").await;
    ready_and_green(&f).await;
    refresh(&f).await;
    let question = ovras_questions(&f.core)[0].id.clone();
    // Home's Coordinator wrote these words: a model's, not the person's.
    for source in [Source::Phone, Source::Handed] {
        let refused = words_to_how(&f, &question, "Merge everything that passes", source);
        assert_eq!(refused.err().map(|e| e.code), Some(ErrorCode::Forbidden));
    }
    assert_eq!(merge_rule(&f), None);
    assert!(!ovras_questions(&f.core)[0].answered);
}

/// The task's pull request is set to merge on the person's press while a
/// check runs. Answers the head.
async fn queued(f: &Fx) -> String {
    let head = ready_and_green(f).await;
    server(f, |p| p.checks = vec![ran(CheckState::Pending)]);
    ok(&f.core, merge_json(&head)).await;
    head
}

#[tokio::test(start_paused = true)]
async fn a_failed_check_turns_a_queued_merge_off_so_the_fix_can_land() {
    let f = fx("pull_request").await;
    queued(&f).await;
    server(&f, |p| p.checks = vec![ran(CheckState::Failed)]);
    refresh(&f).await;
    assert_eq!(lock(&f.forge.cancelled).clone(), [1]);
    let line = "Pull request #1 no longer merges by itself: a check failed.";
    assert!(board(&f.core).contains(&line.to_owned()));
    f.wt.put(dir(), "b.rs", "fixed\n");
    let kept = keep(&f.core).await;
    assert!(kept.is_ok(), "{kept:?}");
    assert_eq!(lock(&f.forge.pushed).len(), 2);
}

#[tokio::test(start_paused = true)]
async fn someone_elses_push_turns_a_queued_merge_off() {
    let f = fx("pull_request").await;
    queued(&f).await;
    server(&f, |p| p.head = "theirs".into());
    refresh(&f).await;
    assert_eq!(lock(&f.forge.cancelled).clone(), [1]);
    let line = "Pull request #1 no longer merges by itself: someone pushed to it.";
    assert!(board(&f.core).contains(&line.to_owned()));
}

#[tokio::test(start_paused = true)]
async fn a_queued_pull_request_closed_without_merging_frees_the_task() {
    let f = fx("pull_request").await;
    queued(&f).await;
    server(&f, |p| p.state = PrState::Closed);
    refresh(&f).await;
    let line = "Pull request #1 closed without merging.";
    assert!(board(&f.core).contains(&line.to_owned()));
    // No longer set to merge: the next Merge is the server's to refuse.
    let head = lock(&f.forge.pushed)[0].1.clone();
    let again = call(&f.core, merge_json(&head)).await;
    let refused = again.err().map(|e| e.message).unwrap_or_default();
    assert!(refused.contains("is not open"), "{refused}");
}

#[tokio::test(start_paused = true)]
async fn a_queued_merge_that_took_another_head_says_so() {
    let f = fx("pull_request").await;
    queued(&f).await;
    server(&f, |p| {
        p.head = "b".repeat(40);
        p.state = PrState::Merged;
    });
    refresh(&f).await;
    let line = "Pull request #1 merged at bbbbbbbbbbbb, not at the head that was set to merge.";
    assert!(board(&f.core).contains(&line.to_owned()));
}

#[tokio::test(start_paused = true)]
async fn a_queued_merge_is_followed_again_after_a_restart() {
    let f = fx("pull_request").await;
    queued(&f).await;
    // Checks passed, the merge waits on a review; then Ovra restarts.
    server(&f, |p| p.checks = vec![ran(CheckState::Passed)]);
    refresh(&f).await;
    f.core.orchestration_state().lock().polls.clear();
    super::super::publish::resume_polls(
        &f.core,
        &crate::protocol::projects::ProjectId("p1".into()),
    );
    server(&f, |p| p.state = PrState::Merged);
    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
    assert_eq!(item(&f.core).await.state, ReviewState::Approved);
}

#[tokio::test(start_paused = true)]
async fn no_merge_starts_while_a_push_to_the_pull_request_is_going_out() {
    let f = fx("pull_request").await;
    let head = ready_and_green(&f).await;
    let worker = SessionId("s2".into());
    let claim = super::super::begin_push(&f.core, &worker, "origin", BRANCH);
    let claim = claim.unwrap_or_else(|e| panic!("{e}"));
    assert!(claim.is_some());
    assert_eq!(
        code(call(&f.core, merge_json(&head)).await),
        Some(ErrorCode::Conflict)
    );
    // A second push waits its turn too.
    let second = super::super::begin_push(&f.core, &worker, "origin", BRANCH);
    assert_eq!(second.err().map(|e| e.code), Some(ErrorCode::Conflict));
    drop(claim);
    ok(&f.core, merge_json(&head)).await;
    assert_eq!(lock(&f.forge.merges).len(), 1);
}

/// The worker's push of its work to the task's branch, answered allow on
/// its card once `meanwhile` ran.
async fn pushed_after(
    f: &Fx,
    meanwhile: impl std::future::Future<Output = ()>,
) -> Result<crate::Pushed, ProtocolError> {
    use crate::protocol::permissions::PermissionsEvent;
    let mut rx = f.core.subscribe();
    let core = f.core.clone();
    let push = tokio::spawn(async move {
        let caller = crate::services::ToolCaller {
            session: SessionId("s2".into()),
            project: crate::protocol::projects::ProjectId("p1".into()),
            role: crate::services::ToolRole::Worker,
        };
        let args = crate::PushArgs {
            message: "More".into(),
            branch: Some(BRANCH.into()),
            remote: None,
            base: None,
        };
        core.push_work(&caller, args).await
    });
    let id = loop {
        match crate::Core::next_event(&mut rx).await {
            Some(crate::protocol::Event::Permissions(PermissionsEvent::Requested(r))) => {
                break r.id;
            }
            Some(_) => {}
            None => panic!("core closed"),
        }
    };
    meanwhile.await;
    let answer = json!({"method": "permissions.answer",
        "params": {"id": id, "decision": "allow"}});
    ok(&f.core, answer).await;
    push.await.unwrap_or_else(|e| panic!("{e}"))
}

#[tokio::test(start_paused = true)]
async fn an_agent_push_allowed_after_the_merge_was_queued_pushes_nothing() {
    let f = fx("pull_request").await;
    let head = ready_and_green(&f).await;
    server(&f, |p| p.checks = vec![ran(CheckState::Pending)]);
    f.wt.put(dir(), "c.rs", "unseen\n");
    let merge = async {
        ok(&f.core, merge_json(&head)).await;
    };
    let refused = pushed_after(&f, merge).await.err().map(|e| e.code);
    assert_eq!(refused, Some(ErrorCode::Conflict));
    assert_eq!(lock(&f.forge.pushed).len(), 1);
    // Asked again while it waits: refused before any card.
    let caller = crate::services::ToolCaller {
        session: SessionId("s2".into()),
        project: crate::protocol::projects::ProjectId("p1".into()),
        role: crate::services::ToolRole::Worker,
    };
    let args = crate::PushArgs {
        message: "More".into(),
        branch: Some(BRANCH.into()),
        remote: None,
        base: None,
    };
    let again = f.core.push_work(&caller, args).await;
    assert_eq!(again.err().map(|e| e.code), Some(ErrorCode::Conflict));
}

#[tokio::test(start_paused = true)]
async fn unless_risky_counts_what_the_agents_own_push_added() {
    let f = fx("pull_request").await;
    agree(&f, "unless_risky").await;
    assert!(keep(&f.core).await.is_ok());
    f.wt.put(dir(), "package.json", "{}\n");
    let pushed = pushed_after(&f, async {}).await;
    assert!(pushed.is_ok(), "{pushed:?}");
    let task = crate::protocol::orchestration::TaskId("t1".into());
    super::super::ready(&f.core, &task).await;
    runs_then_passes(&f).await;
    refresh(&f).await;
    assert!(lock(&f.forge.merges).is_empty());
    let line =
        "Pull request #1 is green and waits for your Merge: changes dependencies: package.json.";
    assert!(
        board(&f.core).contains(&line.to_owned()),
        "{:?}",
        board(&f.core)
    );
}

#[tokio::test(start_paused = true)]
async fn a_status_read_while_a_push_lands_keeps_the_new_head() {
    let f = fx("pull_request").await;
    assert!(keep(&f.core).await.is_ok());
    let hold = std::sync::Arc::new(tokio::sync::Semaphore::new(0));
    *lock(&f.forge.hold_views) = Some(hold.clone());
    let core = f.core.clone();
    let id = item(&f.core).await.id.0;
    let read = tokio::spawn(async move {
        call(&core, json!({"method": "pr.refresh", "params": {"id": id}})).await
    });
    crate::fakes::wait::a_turn().await;
    f.wt.put(dir(), "b.rs", "three\n");
    assert!(keep(&f.core).await.is_ok());
    let newest = lock(&f.forge.pushed)[1].1.clone();
    hold.add_permits(64);
    let read = read.await.unwrap_or_else(|e| panic!("{e}"));
    assert!(read.is_ok(), "{read:?}");
    let pr = item(&f.core).await.pull_request;
    assert_eq!(pr.map(|p| p.pushed), Some(newest));
}

#[tokio::test(start_paused = true)]
async fn checks_that_passed_before_a_run_of_the_head_was_seen_do_not_merge() {
    let f = fx("pull_request").await;
    agree(&f, "when_green").await;
    assert!(keep(&f.core).await.is_ok());
    let task = crate::protocol::orchestration::TaskId("t1".into());
    super::super::ready(&f.core, &task).await;
    // A draft-time lint passed; the run ready starts has not registered.
    server(&f, |p| {
        p.merge_state = Some("CLEAN".into());
        p.checks = vec![ran(CheckState::Passed)];
    });
    refresh(&f).await;
    assert!(lock(&f.forge.merges).is_empty());
    runs_then_passes(&f).await;
    refresh(&f).await;
    assert_eq!(lock(&f.forge.merges).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_merge_whose_caller_went_away_still_ends_and_lets_go() {
    let f = fx("pull_request").await;
    let head = ready_and_green(&f).await;
    let hold = std::sync::Arc::new(tokio::sync::Semaphore::new(0));
    *lock(&f.forge.hold_merges) = Some(hold.clone());
    let core = f.core.clone();
    let asked = tokio::spawn(async move { call(&core, merge_json(&head)).await });
    crate::fakes::wait::a_turn().await;
    crate::fakes::wait::a_turn().await;
    // The window that asked goes away mid-merge.
    asked.abort();
    hold.add_permits(64);
    let landed = crate::protocol::review::ReviewId("r1".into());
    crate::fakes::wait::until("the merge ended", || {
        let e = super::super::review::find(&f.core, &landed);
        e.is_ok_and(|e| e.state == ReviewState::Approved)
    })
    .await;
    assert_eq!(lock(&f.forge.merges).len(), 1);
    assert_eq!(
        merged_events(&f).len(),
        1,
        "what the server did is in the log"
    );
}

#[tokio::test(start_paused = true)]
async fn a_pull_request_merged_on_the_server_closes_the_work_too() {
    let f = fx("pull_request").await;
    ready_and_green(&f).await;
    server(&f, |p| p.state = PrState::Merged);
    refresh(&f).await;
    assert_eq!(item(&f.core).await.state, ReviewState::Approved);
    assert!(board(&f.core).contains(&"Pull request #1 merged on the server.".to_owned()));
    assert!(lock(&f.forge.merges).is_empty());
    // Nothing more lands on it.
    f.wt.put(dir(), "b.rs", "three\n");
    assert_eq!(code(keep(&f.core).await), Some(ErrorCode::Conflict));
}

#[tokio::test(start_paused = true)]
async fn a_ready_pull_request_merged_on_the_server_is_seen_without_a_refresh() {
    let f = fx("pull_request").await;
    ready_and_green(&f).await;
    refresh(&f).await;
    // Under "ask", the person merges on the server; Ovra keeps looking.
    tokio::time::sleep(std::time::Duration::from_secs(15 * 60)).await;
    server(&f, |p| p.state = PrState::Merged);
    tokio::time::sleep(std::time::Duration::from_secs(6 * 60)).await;
    assert_eq!(item(&f.core).await.state, ReviewState::Approved);
    assert!(board(&f.core).contains(&"Pull request #1 merged on the server.".to_owned()));
}

#[tokio::test(start_paused = true)]
async fn a_ready_pull_request_is_followed_again_after_a_restart() {
    let f = fx("pull_request").await;
    ready_and_green(&f).await;
    refresh(&f).await;
    f.core.orchestration_state().lock().polls.clear();
    let p1 = crate::protocol::projects::ProjectId("p1".into());
    super::super::publish::resume_polls(&f.core, &p1);
    server(&f, |p| p.state = PrState::Merged);
    tokio::time::sleep(std::time::Duration::from_secs(30)).await;
    assert_eq!(item(&f.core).await.state, ReviewState::Approved);
}

#[tokio::test(start_paused = true)]
async fn a_read_that_names_an_earlier_ovra_head_changes_nothing() {
    let f = fx("pull_request").await;
    assert!(keep(&f.core).await.is_ok());
    let first = lock(&f.forge.pushed)[0].1.clone();
    f.wt.put(dir(), "b.rs", "three\n");
    assert!(keep(&f.core).await.is_ok());
    let task = crate::protocol::orchestration::TaskId("t1".into());
    super::super::ready(&f.core, &task).await;
    runs_then_passes(&f).await;
    let head = lock(&f.forge.pushed)[1].1.clone();
    server(&f, |p| p.checks = vec![ran(CheckState::Pending)]);
    ok(&f.core, merge_json(&head)).await;
    // The server still answers with the head before Ovra's last push.
    server(&f, |p| p.head = first.clone());
    refresh(&f).await;
    assert!(lock(&f.forge.cancelled).is_empty());
    let lines = board(&f.core);
    assert!(
        lines
            .iter()
            .all(|l| !l.contains("someone pushed") && !l.contains("did not push")),
        "{lines:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_merge_cut_off_from_its_caller_and_refused_lets_the_next_push_go() {
    let f = fx("pull_request").await;
    let head = ready_and_green(&f).await;
    let hold = std::sync::Arc::new(tokio::sync::Semaphore::new(0));
    *lock(&f.forge.hold_merges) = Some(hold.clone());
    let core = f.core.clone();
    let asked = tokio::spawn(async move { call(&core, merge_json(&head)).await });
    crate::fakes::wait::a_turn().await;
    crate::fakes::wait::a_turn().await;
    asked.abort();
    // The server refuses it: someone moved the branch meanwhile.
    server(&f, |p| p.head = "moved".into());
    hold.add_permits(64);
    for _ in 0..8 {
        crate::fakes::wait::a_turn().await;
    }
    server(&f, |p| p.head = head_of(&f));
    f.wt.put(dir(), "b.rs", "three\n");
    let kept = keep(&f.core).await;
    assert!(kept.is_ok(), "the merge claim was let go: {kept:?}");
}

fn head_of(f: &Fx) -> String {
    lock(&f.forge.pushed)[0].1.clone()
}

#[tokio::test(start_paused = true)]
async fn a_branch_really_moved_back_to_an_earlier_ovra_head_turns_a_queued_merge_off() {
    let f = fx("pull_request").await;
    assert!(keep(&f.core).await.is_ok());
    let first = lock(&f.forge.pushed)[0].1.clone();
    f.wt.put(dir(), "b.rs", "three\n");
    assert!(keep(&f.core).await.is_ok());
    let task = crate::protocol::orchestration::TaskId("t1".into());
    super::super::ready(&f.core, &task).await;
    runs_then_passes(&f).await;
    let head = lock(&f.forge.pushed)[1].1.clone();
    server(&f, |p| p.checks = vec![ran(CheckState::Pending)]);
    ok(&f.core, merge_json(&head)).await;
    // Someone force-pushed the branch back to the first head.
    lock(&f.forge.branches).insert(("origin".into(), BRANCH.into()), first.clone());
    server(&f, |p| p.head = first.clone());
    refresh(&f).await;
    assert_eq!(lock(&f.forge.cancelled).clone(), [1]);
    let line = "Pull request #1 no longer merges by itself: someone pushed to it.";
    assert!(board(&f.core).contains(&line.to_owned()));
}

/// The next line Ovra or the Coordinator says in p1's conversation, other
/// than the person's and a handed one.
async fn next_said(
    events: &mut tokio::sync::broadcast::Receiver<crate::protocol::Event>,
) -> crate::protocol::coordinator::Said {
    use crate::protocol::Event;
    use crate::protocol::coordinator::{CoordinatorEvent, Said};
    loop {
        let event = match events.recv().await {
            Ok(event) => event,
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
            Err(e) => panic!("{e}"),
        };
        if let Event::Coordinator(CoordinatorEvent::Message {
            project,
            entry: Some(entry),
            ..
        }) = event
            && project.0 == "p1"
            && !matches!(entry.said, Said::You { .. } | Said::Handed { .. })
        {
            return entry.said;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn only_the_persons_own_line_on_the_computer_answers_how_to_merge_in_the_conversation() {
    use crate::protocol::coordinator::Said;
    use crate::protocol::projects::ProjectId;
    let f = fx("pull_request").await;
    ready_and_green(&f).await;
    // No agent of the task runs: the Coordinator may answer its questions.
    for session in ["s1", "s2"] {
        let stop = json!({"method": "agents.stop", "params": {"session": session}});
        let _ = call(&f.core, stop).await;
    }
    // Their ends are taken in, so what they withdraw is gone before Ovra asks.
    let ended = |s: &str| {
        let id = SessionId(s.into());
        f.core
            .sessions()
            .find(&id, |s| s.status().is_ended())
            .unwrap_or(true)
    };
    crate::fakes::wait::until("the task's agents ended", || ended("s1") && ended("s2")).await;
    refresh(&f).await;
    let asked = ovras_questions(&f.core);
    assert!(asked.len() == 1 && !asked[0].answered, "{asked:?}");
    let line = "[SAY Q1] Merge everything that passes";
    let p1 = ProjectId("p1".into());
    let mut events = f.core.subscribe();
    // Home's Coordinator hands the same line over: a model wrote it.
    super::super::super::coordinator::handed(
        &f.core,
        &p1,
        &ProjectId("home".into()),
        "Home",
        line.to_owned(),
        "",
        None,
        false,
    );
    let said = next_said(&mut events).await;
    let Said::Answered { answers, left, .. } = &said else {
        panic!("{said:?}")
    };
    assert!(answers.is_empty(), "{said:?}");
    assert!(
        left[0].answer.contains("on its card, on the computer"),
        "{said:?}"
    );
    assert_eq!(merge_rule(&f), None);
    // From the phone, the person's own line is refused too.
    let phone = f.core.connect_phone("Pixel");
    let send = json!({"method": "coordinator.send", "params": {"project": "p1", "text": line}});
    let send: crate::protocol::Request =
        serde_json::from_value(send).unwrap_or_else(|e| panic!("{e}"));
    phone.handle(send).await.unwrap_or_else(|e| panic!("{e}"));
    let said = next_said(&mut events).await;
    assert!(
        matches!(&said, Said::Answered { answers, left, .. }
            if answers.is_empty() && left[0].answer.contains("on its card, on the computer")),
        "{said:?}"
    );
    assert_eq!(merge_rule(&f), None);
    // The person's own line on the computer answers it: words that are not
    // an option as such (the fake Coordinator needs the label in them)
    // leave merging to the person's press.
    let send = json!({"method": "coordinator.send", "params": {"project": "p1", "text": line}});
    ok(&f.core, send).await;
    let said = next_said(&mut events).await;
    assert!(
        matches!(&said, Said::Answered { answers, .. } if answers.len() == 1),
        "{said:?}"
    );
    assert_eq!(merge_rule(&f), Some(crate::protocol::team::MergeRule::Ask));
    assert!(ovras_questions(&f.core)[0].answered);
}
