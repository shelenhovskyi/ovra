//! Ovra keeps a task's changes for the person (`docs/specs/auto-keep.md`).

use super::*;
use crate::fakes::wait;
use crate::orchestration::auto_keep;
use crate::protocol::review::{Held, ReviewWarning, ReviewWarningKind};

/// A task whose one idle worker, `s2`, wrote `files` in its copy; answers
/// the copy's folder.
async fn worker(f: &Fx, files: &[(&str, &str)]) -> String {
    let mut rx = f.core.subscribe();
    start_task(&f.core, 3).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, "w", "x", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, "s2", AgentStatus::Idle).await;
    for (path, text) in files {
        f.wt.put(&worker.worktree, path, text);
    }
    worker.worktree
}

fn auto_keep_entries_hold_nothing(core: &Core) -> bool {
    let state = core.orchestration_state();
    let guard = state.lock();
    guard.reviews.iter().all(|r| r.held.is_none())
}

async fn ask_for_review(f: &Fx) {
    let me = caller("s2", ToolRole::Worker);
    let asked = f.core.request_review(&me, None, "done").await;
    assert!(asked.is_ok(), "{asked:?}");
}

async fn first(core: &Core) -> ReviewItem {
    reviews(core)
        .await
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("no item"))
}

/// Waits until the first item is decided.
async fn decided(core: &Core, rx: &mut broadcast::Receiver<Event>) -> ReviewItem {
    loop {
        let item = first(core).await;
        if item.state != ReviewState::Open {
            return item;
        }
        if Core::next_event(rx).await.is_none() {
            panic!("core closed");
        }
    }
}

#[tokio::test]
async fn a_ready_task_is_kept_for_the_person_who_can_undo_it() {
    let f = fx(say()).await;
    set_auto_keep(&f.core, true).await;
    worker(&f, &[("b.rs", "new\n")]).await;
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;

    let item = decided(&f.core, &mut rx).await;
    assert_eq!(item.state, ReviewState::Approved);
    assert!(item.auto_kept && item.can_undo_keep, "{item:?}");
    assert_eq!(
        f.wt.files(ROOT).get("b.rs").map(String::as_str),
        Some("new\n")
    );
    assert!(f.wt.committed.lock().map(|c| c.is_empty()).unwrap_or(false));
    assert_eq!(
        audited(&f).last().map(|(_, e)| e.clone()),
        Some(AuditEvent::ReviewDecided {
            review: ReviewId("r1".into()),
            action: ReviewAction::AutoKept,
            files: vec!["b.rs".into()],
            more_files: 0,
            note: None,
        })
    );
    let told = transcript(&f.core, "s1").await.into_iter().any(|m| {
        matches!(m, AgentMessage::UserText { text, .. } if text.starts_with("Ovra: Worker w had its work kept by Ovra")
            && text.contains("Copied into the project, 1 in all: `b.rs`"))
    });
    assert!(
        told,
        "the coordinator hears who kept it, and which files went in"
    );

    // Undone, it waits for the person's own decision from then on.
    ok(
        &f.core,
        json!({"method": "review.undo_keep", "params": {"id": "r1"}}),
    )
    .await;
    assert_eq!(f.wt.files(ROOT).get("b.rs"), None);
    auto_keep::run(&f.core, &sid("s2")).await;
    let item = first(&f.core).await;
    assert_eq!((item.state, item.auto_kept), (ReviewState::Open, false));
}

#[tokio::test]
async fn with_review_each_task_the_changes_wait() {
    let f = fx(say()).await;
    worker(&f, &[("b.rs", "new\n")]).await;
    ask_for_review(&f).await;
    auto_keep::run(&f.core, &sid("s2")).await;
    assert_eq!(first(&f.core).await.state, ReviewState::Open);
    assert_eq!(f.wt.files(ROOT).get("b.rs"), None);
    let on = ok(&f.core, json!({"method": "review.auto_keep"})).await;
    assert_eq!(on, Response::Review(ReviewResponse::AutoKeep { on: false }));

    // Turned on, what already waits is kept.
    let mut rx = f.core.subscribe();
    set_auto_keep(&f.core, true).await;
    assert_eq!(decided(&f.core, &mut rx).await.state, ReviewState::Approved);
}

#[tokio::test]
async fn how_much_the_coordinator_decides_goes_over_the_setting() {
    let decides = |d: &str| json!({"method": "coordinator.set_decides", "params": {"project": "p1", "decides": d}});
    // Asks you: the person keeps it, though Settings would keep it.
    let f = fx(say()).await;
    set_auto_keep(&f.core, true).await;
    ok(&f.core, decides("asks")).await;
    worker(&f, &[("b.rs", "new\n")]).await;
    ask_for_review(&f).await;
    auto_keep::run(&f.core, &sid("s2")).await;
    assert_eq!(first(&f.core).await.state, ReviewState::Open);

    // On its own: kept once ready, though Settings leave it to the person.
    let f = fx(say()).await;
    ok(&f.core, decides("alone")).await;
    worker(&f, &[("b.rs", "new\n")]).await;
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;
    assert_eq!(decided(&f.core, &mut rx).await.state, ReviewState::Approved);
}

#[tokio::test]
async fn what_needs_the_persons_eyes_waits_for_them() {
    // A protected file; a weakened test. The bar names what held it.
    let cases: [(&[(&str, &str)], Held); 2] = [
        (
            &[("b.rs", "new\n"), (".claude/settings.json", "{}\n")],
            Held::Protected,
        ),
        (
            &[("tests/a_test.rs", "#[ignore]\n#[test]\nfn a() {}\n")],
            Held::Tests {
                warning: Some(ReviewWarning {
                    kind: ReviewWarningKind::TestSkipped,
                    path: "tests/a_test.rs".into(),
                    line: Some(1),
                    old: false,
                    text: Some("#[ignore]".into()),
                }),
            },
        ),
    ];
    for (files, held) in cases {
        let f = fx(say()).await;
        set_auto_keep(&f.core, true).await;
        worker(&f, files).await;
        // The person's own edit since the task started.
        f.wt.put(ROOT, "a.rs", "mine\n");
        ask_for_review(&f).await;
        auto_keep::run(&f.core, &sid("s2")).await;
        let item = first(&f.core).await;
        assert_eq!(item.state, ReviewState::Open, "{files:?}");
        assert_eq!(item.held, Some(held), "{files:?}");
        // Taken in hand, or kept by the person from then on, it no longer says so.
        ok(
            &f.core,
            json!({"method": "review.comment", "params": {"id": "r1", "text": "look"}}),
        )
        .await;
        assert_eq!(first(&f.core).await.held, None);
        set_auto_keep(&f.core, false).await;
        assert!(auto_keep_entries_hold_nothing(&f.core));
    }
}

/// A line that looks like a key holds Ovra's own keep until the person
/// calls it fine; then Ovra keeps the work as it would have.
#[tokio::test]
async fn a_key_holds_the_keep_until_the_person_calls_it_fine() {
    let f = fx(say()).await;
    set_auto_keep(&f.core, true).await;
    // An AWS key id, built at run time so the repository holds none.
    let line = format!("const id = \"{}{}A7KQ2ZR9XW4LM8PT\";", "AK", "IA");
    worker(&f, &[("config.ts", &format!("{line}\n"))]).await;
    ask_for_review(&f).await;
    auto_keep::run(&f.core, &sid("s2")).await;
    let item = first(&f.core).await;
    assert_eq!(item.state, ReviewState::Open);
    let Some(Held::Tests {
        warning: Some(warning),
    }) = &item.held
    else {
        panic!("{:?}", item.held);
    };
    assert_eq!(
        (warning.kind, warning.path.as_str(), warning.line),
        (ReviewWarningKind::Key, "config.ts", Some(1))
    );
    // Every look Ovra had queued holds it too: only the person's answer moves it.
    wait::settle().await;
    auto_keep::run(&f.core, &sid("s2")).await;
    assert_eq!(first(&f.core).await.state, ReviewState::Open);

    let mut rx = f.core.subscribe();
    let fine = json!({"method": "review.key_fine",
        "params": {"id": "r1", "path": "config.ts", "line": 1}});
    ok(&f.core, fine).await;
    let item = decided(&f.core, &mut rx).await;
    assert_eq!(item.state, ReviewState::Approved, "{:?}", item.held);
    assert!(item.auto_kept);
}

/// A part whose lines clash with the person's own edit: its agent combines
/// both, nothing is left for the person to pick (transcript review
/// 2026-12-08, item 2). Kept only once the files hold no markers.
#[tokio::test]
async fn a_parts_clashing_lines_go_to_its_agent_not_the_person() {
    let f = fx(say()).await;
    set_auto_keep(&f.core, true).await;
    let copy = worker(&f, &[("a.rs", "two\n")]).await;
    f.wt.put(ROOT, "a.rs", "mine\n");
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;
    auto_keep::run(&f.core, &sid("s2")).await;
    let item = first(&f.core).await;
    assert_eq!(item.state, ReviewState::Open);
    assert_eq!(item.held, None);
    assert!(
        f.wt.files(&copy)
            .get("a.rs")
            .is_some_and(|a| a.contains("<<<<<<<"))
    );
    let told = transcript(&f.core, "s2").await.into_iter().any(|m| {
        matches!(m, AgentMessage::UserText { text, from: MessageFrom::Ovra, .. } if text.contains(crate::orchestration::resolve::RULES))
    });
    assert!(told);
    until(&mut rx, "s2", AgentStatus::Idle).await;

    // Asked again with the markers still in: nothing lands, the bar says why.
    ask_for_review(&f).await;
    auto_keep::run(&f.core, &sid("s2")).await;
    let item = first(&f.core).await;
    assert_eq!(item.state, ReviewState::Open);
    let clash = Held::Clash {
        files: vec!["a.rs".into()],
    };
    assert_eq!(item.held, Some(clash));
    assert_eq!(
        f.wt.files(ROOT).get("a.rs").map(String::as_str),
        Some("mine\n")
    );
    // Nor does the person's own Keep take the markers in.
    let keep = json!({"method": "review.approve", "params": {
        "id": item.id.0, "commit": null, "fingerprint": item.fingerprint}});
    let Err(refused) = call(&f.core, keep).await else {
        panic!("kept with markers")
    };
    insta::assert_snapshot!(refused.message, @"these files still hold conflict markers; its agent combines them first: a.rs");

    // Combined: kept.
    f.wt.put(&copy, "a.rs", "mine\ntwo\n");
    ask_for_review(&f).await;
    assert_eq!(decided(&f.core, &mut rx).await.state, ReviewState::Approved);
    assert_eq!(
        f.wt.files(ROOT).get("a.rs").map(String::as_str),
        Some("mine\ntwo\n")
    );
}

/// A task of one agent whose file the person changed too waits for them:
/// "Bring in project changes" there is about their own edits.
#[tokio::test]
async fn a_solo_tasks_clash_waits_for_the_person() {
    let f = fx(say()).await;
    set_auto_keep(&f.core, true).await;
    let mut rx = f.core.subscribe();
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "fix it", "agent": "claude", "solo": true}});
    let Response::Orchestration(OrchestrationResponse::Task(task)) = ok(&f.core, start).await
    else {
        panic!("no task");
    };
    let worker = task.workers[0].clone();
    until(&mut rx, &worker.session.0, AgentStatus::Idle).await;
    f.wt.put(&worker.worktree, "a.rs", "two\n");
    f.wt.put(ROOT, "a.rs", "mine\n");
    let me = caller(&worker.session.0, ToolRole::Worker);
    let asked = f.core.request_review(&me, None, "done").await;
    assert!(asked.is_ok(), "{asked:?}");
    auto_keep::run(&f.core, &worker.session).await;
    let item = first(&f.core).await;
    assert_eq!(item.state, ReviewState::Open);
    let clash = Held::Clash {
        files: vec!["a.rs".into()],
    };
    assert_eq!(item.held, Some(clash));
}

#[tokio::test]
async fn a_test_edited_without_losing_an_assertion_is_kept() {
    // Setup moved into a fixture: the test changed, no assertion went.
    let f = fx(say()).await;
    f.wt.put(
        ROOT,
        "tests/a_test.rs",
        "fn a() {\n    setup();\n    assert!(ok());\n}\n",
    );
    set_auto_keep(&f.core, true).await;
    worker(
        &f,
        &[(
            "tests/a_test.rs",
            "fn a(fixture: F) {\n    assert!(ok());\n}\n",
        )],
    )
    .await;
    ask_for_review(&f).await;
    auto_keep::run(&f.core, &sid("s2")).await;
    let item = first(&f.core).await;
    assert_eq!(item.state, ReviewState::Approved, "{:?}", item.held);
}

#[tokio::test]
async fn changes_the_person_asked_for_wait_for_them() {
    let f = fx(say()).await;
    worker(&f, &[("b.rs", "new\n")]).await;
    ask_for_review(&f).await;
    ok(
        &f.core,
        json!({"method": "review.comment", "params": {"id": "r1", "text": "rename it"}}),
    )
    .await;
    set_auto_keep(&f.core, true).await;
    auto_keep::run(&f.core, &sid("s2")).await;
    assert_eq!(first(&f.core).await.state, ReviewState::Open);
}

#[tokio::test]
async fn a_part_whose_files_merge_cleanly_with_the_project_is_kept() {
    let f = fx(say()).await;
    set_auto_keep(&f.core, true).await;
    worker(&f, &[("b.rs", "same\n")]).await;
    // Another part's keep wrote the same file meanwhile.
    f.wt.put(ROOT, "b.rs", "same\n");
    auto_keep::run(&f.core, &sid("s2")).await;
    assert_eq!(
        first(&f.core).await.state,
        ReviewState::Open,
        "not asked yet"
    );
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;
    assert_eq!(decided(&f.core, &mut rx).await.state, ReviewState::Approved);
}

#[tokio::test]
async fn ovra_keeps_by_default() {
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .build();
    let on = ok(&core, json!({"method": "review.auto_keep"})).await;
    assert_eq!(on, Response::Review(ReviewResponse::AutoKeep { on: true }));
}

#[tokio::test]
async fn two_keeps_at_once_copy_the_files_once() {
    // The second Keep waits for the first and then answers as done: the
    // item is kept once and neither Keep fails.
    let f = fx(say()).await;
    worker(&f, &[("b.rs", "new\n")]).await;
    ask_for_review(&f).await;
    let approve = approval(&f.core, "r1", json!(null)).await;
    let (a, b) = tokio::join!(call(&f.core, approve.clone()), call(&f.core, approve));
    let codes: Vec<Option<ErrorCode>> = [a, b]
        .into_iter()
        .map(|r| r.err().map(|e| e.code))
        .collect();
    assert_eq!(codes, vec![None, None]);
    assert_eq!(first(&f.core).await.state, ReviewState::Approved);
}

#[tokio::test]
async fn work_after_a_discard_waits_for_the_person() {
    let f = fx(say()).await;
    let copy = worker(&f, &[("b.rs", "new\n")]).await;
    ask_for_review(&f).await;
    ok(
        &f.core,
        json!({"method": "review.reject", "params": {"id": "r1"}}),
    )
    .await;
    set_auto_keep(&f.core, true).await;
    // The person asks again; the worker's new work opens a new item.
    let mut rx = f.core.subscribe();
    ok(
        &f.core,
        json!({"method": "review.comment", "params": {"id": "r1", "text": "try again"}}),
    )
    .await;
    until(&mut rx, "s2", AgentStatus::Idle).await;
    f.wt.put(&copy, "b.rs", "newer\n");
    ask_for_review(&f).await;
    assert_eq!(reviews(&f.core).await.len(), 2, "a new item");
    auto_keep::run(&f.core, &sid("s2")).await;
    let states: Vec<ReviewState> = reviews(&f.core).await.iter().map(|i| i.state).collect();
    assert!(!states.contains(&ReviewState::Approved), "{states:?}");
}

/// ADR 0042 decision 8 (A3, A4): a part that ends with changes and no
/// report gets Ovra's finish note, not its lead's wake; three such ends stop
/// it, its lead hears that once, and nothing of it is kept or resumed.
#[tokio::test]
async fn a_part_that_never_reports_gets_finish_notes_and_stops_after_three() {
    let f = fx(say()).await;
    set_auto_keep(&f.core, true).await;
    worker(&f, &[("b.rs", "new\n")]).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let before = turn_notes(&f.core, "s1").await.len();
    let sent = f
        .core
        .send_message(&boss, &SessionId("s2".into()), "go on")
        .await;
    assert!(sent.is_ok(), "{sent:?}");
    let told = turn_notes_past(&f.core, "s1", before).await;
    assert_eq!(told.len(), before + 1, "{told:?}");
    assert!(told[before].contains("failed 3 times in a row"), "{told:?}");
    let finish = transcript(&f.core, "s2")
        .await
        .into_iter()
        .filter(|m| matches!(m, AgentMessage::UserText { text, .. } if text == crate::orchestration::parts::FINISH))
        .count();
    assert_eq!(finish, 2, "two notes, then the third end stops it");
    let item = first(&f.core).await;
    assert_eq!(item.state, ReviewState::Open, "{item:?}");
    let again = f
        .core
        .send_message(&boss, &SessionId("s2".into()), "try again")
        .await;
    assert_eq!(code(again), ErrorCode::Conflict);
}

/// ADR 0042 decision 8 (A2): a request for review describes the copy it was
/// made for. Rework that changes the copy and ends without a new request
/// voids it, so neither Ovra's Keep nor the lead's takes the half-done copy.
#[tokio::test(start_paused = true)]
async fn rework_that_ends_without_a_request_voids_the_earlier_one() {
    let rework = vec![Step::Say("on it"), Step::Wait(5_000), Step::Say("halfway")];
    let f = fx(vec![vec![Step::Say("x")], rework]).await;
    let dir = worker(&f, &[("b.rs", "new\n")]).await;
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let sent = f
        .core
        .send_message(&boss, &SessionId("s2".into()), "also c.rs")
        .await;
    assert!(sent.is_ok(), "{sent:?}");
    until(&mut rx, "s2", AgentStatus::Working).await;
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    f.wt.put(&dir, "c.rs", "half\n");
    until(&mut rx, "s2", AgentStatus::Idle).await;
    wait::until("the turn's end read", || {
        !crate::orchestration::parts::ending(&f.core, &SessionId("s2".into()))
    })
    .await;
    set_auto_keep(&f.core, true).await;
    auto_keep::run(&f.core, &SessionId("s2".into())).await;
    assert_eq!(first(&f.core).await.state, ReviewState::Open, "not kept");
}

/// A2: a turn that leaves the copy as it found it voids nothing, whatever
/// changed the copy meanwhile (here the project's changes brought in).
#[tokio::test]
async fn a_turn_that_leaves_the_copy_alone_keeps_the_request() {
    let f = fx(say()).await;
    let dir = worker(&f, &[("b.rs", "new\n")]).await;
    ask_for_review(&f).await;
    f.wt.put(&dir, "d.rs", "theirs\n");
    let boss = caller("s1", ToolRole::Coordinator);
    let before = turn_notes(&f.core, "s1").await.len();
    let sent = f
        .core
        .send_message(&boss, &SessionId("s2".into()), "what did you test?")
        .await;
    assert!(sent.is_ok(), "{sent:?}");
    let told = turn_notes_past(&f.core, "s1", before).await;
    assert!(
        told[before].contains("its request for review stands"),
        "{told:?}"
    );
    set_auto_keep(&f.core, true).await;
    auto_keep::run(&f.core, &SessionId("s2".into())).await;
    assert_eq!(first(&f.core).await.state, ReviewState::Approved);
}

/// A4: only the person goes on with a part Ovra stopped. Its lead's
/// request on its behalf is taken, but does not resume it; the person's
/// own message does.
#[tokio::test]
async fn only_the_person_goes_on_with_a_stopped_part() {
    let f = fx(say()).await;
    worker(&f, &[("b.rs", "new\n")]).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let s2 = SessionId("s2".into());
    let before = turn_notes(&f.core, "s1").await.len();
    assert!(f.core.send_message(&boss, &s2, "go on").await.is_ok());
    let told = turn_notes_past(&f.core, "s1", before).await;
    assert!(told[before].contains("failed 3 times in a row"), "{told:?}");

    let behalf = f
        .core
        .request_review(&boss, Some(&s2), "usable as is")
        .await;
    assert!(behalf.is_ok(), "{behalf:?}");
    let again = f.core.send_message(&boss, &s2, "one more thing").await;
    assert_eq!(code(again), ErrorCode::Conflict);

    let mut rx = f.core.subscribe();
    ok(
        &f.core,
        json!({"method": "agents.send", "params": {"session": "s2", "text": "carry on"}}),
    )
    .await;
    until(&mut rx, "s2", AgentStatus::Idle).await;
    let resumed = f.core.send_message(&boss, &s2, "one more thing").await;
    assert!(resumed.is_ok(), "{resumed:?}");
}

/// A2: a request the part makes while its last turn's end is still read
/// (asking while idle, with no turn of its own) is its report: the read
/// leaves it standing and sends no finish note.
#[tokio::test(start_paused = true)]
async fn a_request_made_while_an_end_is_read_stands() {
    // Each later turn takes a while of paused time, so the test acts
    // inside it.
    let turn = vec![Step::Say("on it"), Step::Wait(5_000), Step::Say("so far")];
    let f = fx(vec![vec![Step::Say("x")], turn.clone(), turn]).await;
    let dir = worker(&f, &[("b.rs", "new\n")]).await;
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;
    let s2 = SessionId("s2".into());
    // The copy changes while the next turn runs; the end's read of it waits.
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(f.core.send_message(&boss, &s2, "also c.rs").await.is_ok());
    until(&mut rx, "s2", AgentStatus::Working).await;
    // The turn start's own look is done; then the turn edits the copy, and
    // every look from now on waits, its end's read among them.
    wait::settle().await;
    f.wt.put(&dir, "c.rs", "half\n");
    f.wt.hold_looks(usize::MAX);
    until(&mut rx, "s2", AgentStatus::Idle).await;
    wait::until("the end's read waits", || {
        crate::orchestration::parts::ending(&f.core, &s2)
            && f.wt.looks_held.load(std::sync::atomic::Ordering::SeqCst) >= 2
    })
    .await;
    // The request is recorded at once; its own look of the copy waits too
    // (as does any read of the review list meanwhile).
    wait::settle().await;
    let held = f.wt.looks_held.load(std::sync::atomic::Ordering::SeqCst);
    let core = f.core.clone();
    let asked = tokio::spawn(async move {
        let me = caller("s2", ToolRole::Worker);
        core.request_review(&me, None, "done with c.rs").await
    });
    wait::until("the request's look", || {
        f.wt.looks_held.load(std::sync::atomic::Ordering::SeqCst) > held
    })
    .await;
    f.wt.release_looks();
    let asked = asked.await.unwrap_or_else(|e| panic!("{e}"));
    assert!(asked.is_ok(), "{asked:?}");
    wait::until("the end read", || {
        !crate::orchestration::parts::ending(&f.core, &s2)
    })
    .await;
    let finish = transcript(&f.core, "s2")
        .await
        .into_iter()
        .filter(|m| matches!(m, AgentMessage::UserText { text, .. } if text == crate::orchestration::parts::FINISH))
        .count();
    assert_eq!(finish, 0);
    set_auto_keep(&f.core, true).await;
    auto_keep::run(&f.core, &s2).await;
    assert_eq!(first(&f.core).await.state, ReviewState::Approved);
}

/// A2: a turn that starts while an earlier end is read and changes
/// nothing does not save the request the earlier turn's rework voided: each
/// turn is judged from its own start, and the part is told to finish.
#[tokio::test(start_paused = true)]
async fn a_turn_started_while_an_end_is_read_answers_for_it() {
    let turn = vec![Step::Say("on it"), Step::Wait(5_000), Step::Say("so far")];
    let f = fx(vec![vec![Step::Say("x")], turn.clone(), turn]).await;
    let dir = worker(&f, &[("b.rs", "new\n")]).await;
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;
    let s2 = SessionId("s2".into());
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(f.core.send_message(&boss, &s2, "also c.rs").await.is_ok());
    until(&mut rx, "s2", AgentStatus::Working).await;
    wait::settle().await;
    f.wt.put(&dir, "c.rs", "half\n");
    // The two looks at its end wait, the end's read among them.
    f.wt.hold_looks(2);
    until(&mut rx, "s2", AgentStatus::Idle).await;
    wait::until("the end's read waits", || {
        crate::orchestration::parts::ending(&f.core, &s2)
            && f.wt.looks_held.load(std::sync::atomic::Ordering::SeqCst) >= 2
    })
    .await;
    // The person writes; the new turn changes nothing, asks for nothing and
    // ends while the first end is still read: its own end waits its turn.
    ok(
        &f.core,
        json!({"method": "agents.send", "params": {"session": "s2", "text": "how is it going?"}}),
    )
    .await;
    until(&mut rx, "s2", AgentStatus::Working).await;
    until(&mut rx, "s2", AgentStatus::Idle).await;
    wait::settle().await;
    f.wt.release_looks();
    // Notes sent while a turn runs reach it together.
    wait::until_async("the stop", async || {
        turn_notes(&f.core, "s1")
            .await
            .iter()
            .any(|n| n.contains("failed 3 times in a row"))
    })
    .await;
    let finish = transcript(&f.core, "s2")
        .await
        .iter()
        .filter(|m| matches!(m, AgentMessage::UserText { text, .. } if text == crate::orchestration::parts::FINISH))
        .count();
    assert_eq!(finish, 2);
    let notes = turn_notes(&f.core, "s1").await;
    assert!(
        !notes
            .iter()
            .any(|n| n.contains("request for review stands")),
        "{notes:?}"
    );
    set_auto_keep(&f.core, true).await;
    auto_keep::run(&f.core, &s2).await;
    assert_eq!(first(&f.core).await.state, ReviewState::Open, "not kept");
}

/// A2: while a part's turn end is read, the person's own Keep goes ahead:
/// it never relied on the part's request (Ovra's Keep and the lead's wait,
/// `rework_that_ends_without_a_request_voids_the_earlier_one`).
#[tokio::test(start_paused = true)]
async fn only_the_persons_keep_goes_ahead_while_an_end_is_read() {
    let turn = vec![Step::Say("on it"), Step::Wait(5_000), Step::Say("so far")];
    let f = fx(vec![vec![Step::Say("x")], turn]).await;
    let dir = worker(&f, &[("b.rs", "new\n")]).await;
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;
    let s2 = SessionId("s2".into());
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(f.core.send_message(&boss, &s2, "also c.rs").await.is_ok());
    until(&mut rx, "s2", AgentStatus::Working).await;
    wait::settle().await;
    f.wt.put(&dir, "c.rs", "half\n");
    // What the person reads before they press Keep.
    let shown = first(&f.core).await;
    let (id, seen) = (shown.id.0, shown.fingerprint);
    // The two looks at its end wait, the end's read among them.
    f.wt.hold_looks(2);
    until(&mut rx, "s2", AgentStatus::Idle).await;
    wait::until("the end's read waits", || {
        crate::orchestration::parts::ending(&f.core, &s2)
            && f.wt.looks_held.load(std::sync::atomic::Ordering::SeqCst) >= 2
    })
    .await;
    let keep = json!({"method": "review.approve", "params": {"id": id, "commit": null, "fingerprint": seen}});
    let kept = call(&f.core, keep).await;
    assert!(
        crate::orchestration::parts::ending(&f.core, &s2),
        "still read"
    );
    f.wt.release_looks();
    assert!(kept.is_ok(), "{kept:?}");
    assert_eq!(first(&f.core).await.state, ReviewState::Approved);
}

/// A4: only a failure that is the part's own counts: not one Ovra tries
/// again by itself, nor one only the person can fix, nor any of a lead.
/// The rule is read directly: a failed session ends, and the fake plays
/// Ovra's notes as empty turns, so no scripted failure lands as a third
/// attempt.
#[tokio::test]
async fn only_a_parts_own_failures_count() {
    let f = fx(say()).await;
    worker(&f, &[]).await;
    let (part, lead) = (SessionId("s2".into()), SessionId("s1".into()));
    let own = |session: &SessionId, line: &str| {
        crate::orchestration::parts::own_failure(&f.core, session, line)
    };
    let lines = [
        "the model crashed",
        "API Error: 529 overloaded",
        "Please log in again",
        "Your plan has no access to Fable",
    ];
    let counted: Vec<bool> = lines.iter().map(|l| own(&part, l)).collect();
    assert_eq!(counted, vec![true, false, false, false], "{lines:?}");
    assert!(!own(&lead, "the model crashed"));
}

/// The project's "Checks before Keep" step names a Claude template.
async fn set_checker(f: &Fx) {
    ok(
        &f.core,
        json!({"method": "team.save_template", "params": {"project": "p1", "place": "personal",
            "template": {"name": "checker", "does": "checks", "instructions": "Look at the tests."}}}),
    )
    .await;
    ok(
        &f.core,
        json!({"method": "team.set_steps", "params": {"project": "p1", "steps": {"checks": "checker"}}}),
    )
    .await;
}

/// Waits until the first item is held for `why`.
async fn held(core: &Core, rx: &mut broadcast::Receiver<Event>, why: Held) -> ReviewItem {
    loop {
        let item = first(core).await;
        if item.held.as_ref() == Some(&why) {
            return item;
        }
        if Core::next_event(rx).await.is_none() {
            panic!("core closed");
        }
    }
}

#[tokio::test]
async fn a_part_is_kept_once_its_check_before_keep_found_nothing() {
    let f = fx(vec![vec![Step::Say("No problems found.")]]).await;
    set_auto_keep(&f.core, true).await;
    set_checker(&f).await;
    ok(
        &f.core,
        json!({"method": "team.set_more", "params": {"project": "p1",
            "more": {"done_means": ["The tests pass"]}}}),
    )
    .await;
    let copy = worker(&f, &[("b.rs", "new\n")]).await;
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;
    assert_eq!(decided(&f.core, &mut rx).await.state, ReviewState::Approved);
    let started = f
        .agent
        .started
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
    let check = started
        .iter()
        .find(|s| {
            s.prompt
                .contains("Check these changes before they are kept")
        })
        .unwrap_or_else(|| panic!("no check started"));
    assert_eq!(check.mode, SessionMode::Research);
    // It reads the part's own copy, as a second opinion does.
    assert_eq!(check.cwd, PathBuf::from(&copy));
    assert!(check.prompt.contains("b.rs"));
    assert!(check.prompt.contains("Look at the tests."));
    // The person's lines of what done means are checked too.
    assert!(
        check
            .prompt
            .contains("do not meet is a problem:\n- The tests pass")
    );
}

#[tokio::test]
async fn problems_the_check_before_keep_found_go_to_the_lead_and_hold_the_keep() {
    let f = fx(say()).await;
    set_auto_keep(&f.core, true).await;
    set_checker(&f).await;
    worker(&f, &[("b.rs", "new\n")]).await;
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;
    let item = held(&f.core, &mut rx, Held::Checker).await;
    assert_eq!(item.state, ReviewState::Open);
    assert_eq!(f.wt.files(ROOT).get("b.rs"), None);
    let told = transcript(&f.core, "s1").await.into_iter().any(|m| {
        matches!(m, AgentMessage::UserText { text, .. }
            if text.starts_with("Ovra: The check before Keep of worker w by checker found problems")
            && text.contains("<untrusted origin=\"check before keep\">on it</untrusted>"))
    });
    assert!(told, "the lead hears what the check found");
}

#[tokio::test]
async fn a_check_before_keep_that_cannot_run_leaves_the_part_to_the_person() {
    let f = fx(say()).await;
    set_auto_keep(&f.core, true).await;
    set_checker(&f).await;
    ok(
        &f.core,
        json!({"method": "agents.set_research_limit", "params": {"limit": 0}}),
    )
    .await;
    worker(&f, &[("b.rs", "new\n")]).await;
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;
    held(&f.core, &mut rx, Held::Checker).await;
    let told = transcript(&f.core, "s1").await.into_iter().any(|m| {
        matches!(m, AgentMessage::UserText { text, .. }
            if text.contains("could not run: research agents are turned off in Settings"))
    });
    assert!(told);
}

/// Waits until a check before Keep of the first item ended.
async fn checked(core: &Core, rx: &mut broadcast::Receiver<Event>) {
    loop {
        let done = {
            let state = core.orchestration_state();
            let guard = state.lock();
            !guard.checked.is_empty() && guard.checkers.is_empty()
        };
        if done {
            return;
        }
        if Core::next_event(rx).await.is_none() {
            panic!("core closed");
        }
    }
}

fn checks_started(f: &Fx) -> usize {
    f.agent
        .started
        .lock()
        .map(|s| {
            s.iter()
                .filter(|s| {
                    s.prompt
                        .contains("Check these changes before they are kept")
                })
                .count()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn max_checks_before_keep_on_opus_when_the_project_names_no_checker() {
    let f = fx(vec![vec![Step::Say("No problems found.")]]).await;
    set_auto_keep(&f.core, true).await;
    set_pace(&f, "max").await;
    worker(&f, &[("b.rs", "new\n")]).await;
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;
    assert_eq!(decided(&f.core, &mut rx).await.state, ReviewState::Approved);
    let started = f
        .agent
        .started
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
    let check = started
        .iter()
        .find(|s| {
            s.prompt
                .contains("Check these changes before they are kept")
        })
        .unwrap_or_else(|| panic!("no check started"));
    assert_eq!(check.mode, SessionMode::Research);
    assert_eq!(
        check.level.model,
        Some(crate::protocol::agents::AgentModel::Opus)
    );
    assert_eq!(
        check.level.effort,
        Some(crate::protocol::levels::AgentEffort::High)
    );
    assert!(!check.prompt.contains("<template"), "{}", check.prompt);
}

#[tokio::test]
async fn economy_keeps_without_the_check_before_keep() {
    let f = fx(say()).await;
    set_auto_keep(&f.core, true).await;
    set_checker(&f).await;
    set_pace(&f, "economy").await;
    worker(&f, &[("b.rs", "new\n")]).await;
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;
    assert_eq!(decided(&f.core, &mut rx).await.state, ReviewState::Approved);
    assert_eq!(checks_started(&f), 0);
}

#[tokio::test]
async fn a_check_before_keep_waits_for_a_research_place() {
    let f = fx(vec![vec![Step::Say("No problems found.")]]).await;
    set_auto_keep(&f.core, true).await;
    set_checker(&f).await;
    ok(
        &f.core,
        json!({"method": "agents.set_research_limit", "params": {"limit": 1}}),
    )
    .await;
    worker(&f, &[("b.rs", "new\n")]).await;
    // Another research agent holds the one place.
    let project = crate::protocol::projects::ProjectId("p1".into());
    f.core
        .orchestration_state()
        .lock()
        .reserved_research
        .insert(project.clone(), 1);
    ask_for_review(&f).await;
    auto_keep::run(&f.core, &sid("s2")).await;
    assert_eq!(first(&f.core).await.state, ReviewState::Open);
    assert_eq!(checks_started(&f), 0);
    // The place frees: the check runs, and then Ovra keeps.
    f.core
        .orchestration_state()
        .lock()
        .reserved_research
        .remove(&project);
    let mut rx = f.core.subscribe();
    ok(
        &f.core,
        json!({"method": "agents.set_research_limit", "params": {"limit": 1}}),
    )
    .await;
    assert_eq!(decided(&f.core, &mut rx).await.state, ReviewState::Approved);
    assert_eq!(checks_started(&f), 1);
}

#[tokio::test]
async fn a_set_check_whose_template_is_gone_holds_the_part() {
    let f = fx(say()).await;
    set_auto_keep(&f.core, true).await;
    ok(
        &f.core,
        json!({"method": "team.set_steps", "params": {"project": "p1", "steps": {"checks": "gone"}}}),
    )
    .await;
    worker(&f, &[("b.rs", "new\n")]).await;
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;
    held(&f.core, &mut rx, Held::Checker).await;
    assert_eq!(f.wt.files(ROOT).get("b.rs"), None);
    let told = transcript(&f.core, "s1").await.into_iter().any(|m| {
        matches!(m, AgentMessage::UserText { text, .. }
            if text.contains("could not run: its template gone is missing"))
    });
    assert!(told);
}

#[tokio::test]
async fn a_clean_check_counts_only_for_the_files_it_read() {
    use crate::orchestration::{checker, review};
    let f = fx(vec![vec![Step::Say("No problems found.")]]).await;
    set_checker(&f).await;
    let copy = worker(&f, &[("b.rs", "new\n")]).await;
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;
    checked(&f.core, &mut rx).await;
    // The review bar no longer says a check runs.
    assert!(!first(&f.core).await.checking);
    let entry = review::of_session(&f.core, &sid("s2")).unwrap_or_else(|| panic!("no item"));
    let (_, files, _) = review::listed(&f.core, &entry, None)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        checker::gate(&f.core, &entry, files.as_ref()).await,
        checker::Gate::Passed
    );
    // The part changed a file since: the check reads it again.
    f.wt.put(&copy, "b.rs", "newer\n");
    let (_, files, _) = review::listed(&f.core, &entry, None)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        checker::gate(&f.core, &entry, files.as_ref()).await,
        checker::Gate::Waits
    );
    assert_eq!(checks_started(&f), 2);
    // The review bar says it runs, and the person's Keep waits for it too.
    assert!(first(&f.core).await.checking);
    let refused = call(&f.core, approval(&f.core, &entry.id.0, json!(null)).await).await;
    assert_eq!(code(refused), ErrorCode::Conflict);
}

/// Parts and their lead say `say()`; every other session (the checker)
/// plays `checker`.
async fn fx_checker(checker: Vec<Vec<Step>>) -> Fx {
    let agent = ScriptedAgent::new(checker)
        .for_role(ToolRole::Coordinator, say())
        .for_role(ToolRole::Worker, say());
    fx_of(agent, None).await
}

#[tokio::test]
async fn a_checker_that_says_what_it_reads_first_still_found_nothing() {
    let f = fx_checker(vec![vec![
        Step::Say("I'll read the changed files."),
        Step::Say("No problems found."),
    ]])
    .await;
    set_auto_keep(&f.core, true).await;
    set_checker(&f).await;
    worker(&f, &[("b.rs", "new\n")]).await;
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;
    assert_eq!(decided(&f.core, &mut rx).await.state, ReviewState::Approved);
}

#[tokio::test]
async fn a_checker_that_fails_at_once_holds_the_part_and_frees_keep() {
    let f = fx_checker(vec![vec![Step::Fail("no plan left")]]).await;
    set_auto_keep(&f.core, true).await;
    set_checker(&f).await;
    worker(&f, &[("b.rs", "new\n")]).await;
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;
    let item = held(&f.core, &mut rx, Held::Checker).await;
    // Nothing runs any more: the person's Keep goes through.
    ok(&f.core, approval(&f.core, &item.id.0, json!(null)).await).await;
    assert_eq!(
        f.wt.files(ROOT).get("b.rs").map(String::as_str),
        Some("new\n")
    );
}

#[tokio::test]
async fn a_solo_tasks_check_findings_show_on_its_board() {
    use crate::protocol::board::EntryBody;
    let f = fx_checker(vec![vec![Step::Say("- [high] a.rs:1 - it breaks")]]).await;
    set_auto_keep(&f.core, true).await;
    set_checker(&f).await;
    let mut rx = f.core.subscribe();
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "fix it", "agent": "claude", "solo": true}});
    let Response::Orchestration(OrchestrationResponse::Task(task)) = ok(&f.core, start).await
    else {
        panic!("no task");
    };
    let worker = task.workers[0].clone();
    until(&mut rx, &worker.session.0, AgentStatus::Idle).await;
    f.wt.put(&worker.worktree, "a.rs", "one\ntwo\n");
    let me = caller(&worker.session.0, ToolRole::Worker);
    let asked = f.core.request_review(&me, None, "done").await;
    assert!(asked.is_ok(), "{asked:?}");
    held(&f.core, &mut rx, Held::Checker).await;
    let (entries, _) = f.core.board_read(&me, 0).unwrap_or_else(|e| panic!("{e}"));
    let noted = entries.iter().any(|e| {
        matches!(&e.body, EntryBody::Ovra { text }
            if text.contains("found problems") && text.contains("it breaks"))
    });
    assert!(noted, "{entries:?}");
}

#[tokio::test]
async fn a_finishing_check_keeps_its_claim_until_its_answer_is_recorded() {
    use crate::orchestration::{checker, review};
    let f = fx(say()).await;
    set_auto_keep(&f.core, true).await;
    set_checker(&f).await;
    worker(&f, &[("b.rs", "new\n")]).await;
    ask_for_review(&f).await;
    let entry = review::of_session(&f.core, &sid("s2")).unwrap_or_else(|| panic!("no item"));
    let (_, files, _) = review::listed(&f.core, &entry, None)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    // Whatever the check did, while a claim stands no second check starts.
    let before = checks_started(&f);
    let claimed = f
        .core
        .orchestration_state()
        .lock()
        .checkers
        .contains_key(&entry.id);
    if claimed {
        assert_eq!(
            checker::gate(&f.core, &entry, files.as_ref()).await,
            checker::Gate::Waits
        );
        checker::start_waiting(&f.core, None);
        assert_eq!(checks_started(&f), before);
    }
    // Its answer ("on it") is recorded as problems, and stands.
    let mut rx = f.core.subscribe();
    let item = held(&f.core, &mut rx, Held::Checker).await;
    assert_eq!(item.state, ReviewState::Open);
    assert_eq!(
        checker::gate(&f.core, &entry, files.as_ref()).await,
        checker::Gate::Held
    );
    assert_eq!(checks_started(&f), 1);
}

#[tokio::test]
async fn work_its_agent_did_not_check_goes_back_to_it_once_before_it_is_kept() {
    let f = fx(say()).await;
    set_auto_keep(&f.core, true).await;
    worker(&f, &[("b.rs", "new\n")]).await;
    let me = caller("s2", ToolRole::Worker);
    let unchecked = "Done: turned the animation off\nChecked: Not checked\nLeft: Nothing";
    let asked = f.core.request_review(&me, None, unchecked).await;
    assert!(asked.is_ok(), "{asked:?}");
    let mut rx = f.core.subscribe();
    auto_keep::run(&f.core, &sid("s2")).await;
    assert_eq!(first(&f.core).await.state, ReviewState::Open);
    let told = transcript(&f.core, "s2").await.into_iter().any(|m| {
        matches!(m, AgentMessage::UserText { text, .. } if text.starts_with("Ovra: your summary says you did not check"))
    });
    assert!(told, "the agent hears to check its work first");

    // Asked once: kept after that, checked or not, without asking the person.
    until(&mut rx, "s2", AgentStatus::Idle).await;
    let again = f.core.request_review(&me, None, unchecked).await;
    assert!(again.is_ok(), "{again:?}");
    assert_eq!(decided(&f.core, &mut rx).await.state, ReviewState::Approved);
}

/// At Auto the task's protected files (CLAUDE.md, agent settings) are kept
/// with the rest, whole: nothing is left out for the person (owner,
/// 2026-12-08).
#[tokio::test]
async fn at_auto_protected_files_are_kept_with_the_rest() {
    let f = fx(say()).await;
    set_auto_keep(&f.core, true).await;
    worker(&f, &[("b.rs", "new\n"), (".claude/settings.json", "{}\n")]).await;
    ok(
        &f.core,
        json!({"method": "agents.set_access", "params": {"session": "s1", "level": "auto"}}),
    )
    .await;
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;
    let item = decided(&f.core, &mut rx).await;
    assert_eq!(item.state, ReviewState::Approved, "{item:?}");
    assert!(item.not_copied.is_empty(), "{item:?}");
    let main = f.wt.files(ROOT);
    assert_eq!(
        main.get(".claude/settings.json").map(String::as_str),
        Some("{}\n")
    );
}

/// At Auto a part with a protected file whose other file the project
/// changed apart from its lines is merged and kept: a clean merge never
/// holds Ovra's Keep (2026-12-11).
#[tokio::test]
async fn at_auto_a_clean_merge_with_protected_files_is_kept() {
    let f = fx(say()).await;
    set_auto_keep(&f.core, true).await;
    worker(&f, &[("a.rs", "part\none\n"), ("AGENTS.md", "rules\n")]).await;
    f.wt.put(ROOT, "a.rs", "one\nlead\n");
    ok(
        &f.core,
        json!({"method": "agents.set_access", "params": {"session": "s1", "level": "auto"}}),
    )
    .await;
    let mut rx = f.core.subscribe();
    ask_for_review(&f).await;
    let item = decided(&f.core, &mut rx).await;
    assert_eq!(item.state, ReviewState::Approved, "{item:?}");
    let main = f.wt.files(ROOT);
    assert_eq!(
        main.get("a.rs").map(String::as_str),
        Some("part\none\nlead\n")
    );
    assert_eq!(main.get("AGENTS.md").map(String::as_str), Some("rules\n"));
}

#[tokio::test]
async fn ovra_keeps_nothing_into_a_read_only_project() {
    let f = fx(say()).await;
    set_auto_keep(&f.core, true).await;
    worker(&f, &[("b.rs", "new\n")]).await;
    ask_for_review(&f).await;
    // Marked read only with its review open (as left from before).
    let groups = crate::protocol::projects::Groups {
        next: 1,
        list: vec![crate::protocol::projects::Group {
            id: crate::protocol::projects::GroupId("g0".into()),
            name: "work".into(),
            projects: vec![ProjectId("p1".into())],
            read_only: vec![ProjectId("p1".into())],
        }],
    };
    f.core
        .project_store()
        .set_groups(&groups)
        .unwrap_or_else(|e| panic!("{e}"));
    auto_keep::run(&f.core, &sid("s2")).await;
    assert_eq!(first(&f.core).await.state, ReviewState::Open);
    assert_eq!(f.wt.files(ROOT).get("b.rs"), None);
}
