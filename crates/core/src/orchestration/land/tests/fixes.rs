//! A check that fails on the task's pull request goes to its agent by
//! itself, twice, then the board says so (`land::fixes`).

use super::*;
use crate::protocol::orchestration::TaskId;
use crate::protocol::pr::{CheckState, PrCheck, PrStatus};

fn check(state: CheckState) -> PrCheck {
    PrCheck {
        name: "test".into(),
        state,
        url: None,
        run: Some(7),
    }
}

fn server(f: &Fx, change: impl FnOnce(&mut PrStatus)) {
    if let Some(pull) = lock(&f.forge.pulls).get_mut(&1) {
        change(pull);
    }
}

/// The person's Refresh of the pull request, on the item that holds it now
/// (the last kept part's).
async fn refresh(f: &Fx) {
    let listed = ok(
        &f.core,
        json!({"method": "review.list", "params": {"project": "p1"}}),
    )
    .await;
    let Response::Review(crate::protocol::review::ReviewResponse::List(items)) = listed else {
        panic!("no list");
    };
    // Newest first: the last kept part's item holds it.
    let holder = items.into_iter().find(|i| i.pull_request.is_some());
    let id = holder.unwrap_or_else(|| panic!("no pull request")).id.0;
    ok(
        &f.core,
        json!({"method": "pr.refresh", "params": {"id": id}}),
    )
    .await;
}

/// The lines of the log the lead was sent, counted.
fn logs_told(core: &Core) -> usize {
    told(core).matches("failed on the head Ovra pushed").count()
}

/// A part the lead started (`session`, named `name`) changed `file`, and
/// the person kept it: it lands on the pull request as a new head.
async fn a_fix_lands(f: &Fx, name: &str, session: &str, file: &str) -> String {
    use crate::protocol::agents::{AgentStatus, AgentsEvent};
    use crate::protocol::projects::ProjectId;
    use crate::services::{ToolCaller, ToolRole};
    let boss = ToolCaller {
        session: SessionId("s1".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Coordinator,
    };
    let mut rx = f.core.subscribe();
    let part = f
        .core
        .spawn_agent(&boss, name, "fix the check", false)
        .await;
    assert!(part.is_ok(), "{part:?}");
    loop {
        match Core::next_event(&mut rx).await {
            Some(crate::protocol::Event::Agents(AgentsEvent::Status {
                session: s,
                status,
                ..
            })) if s.0 == session && status == AgentStatus::Idle => break,
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
    f.wt.put(dir().with_file_name(name), file, "fixed\n");
    let listed = ok(
        &f.core,
        json!({"method": "review.list", "params": {"project": "p1"}}),
    )
    .await;
    let Response::Review(crate::protocol::review::ReviewResponse::List(items)) = listed else {
        panic!("no list");
    };
    let shown = items.into_iter().find(|i| i.session.0 == session);
    let shown = shown.unwrap_or_else(|| panic!("no item of {session}"));
    let keep = json!({"method": "review.approve", "params": {
        "id": shown.id.0, "commit": null, "fingerprint": shown.fingerprint}});
    let kept = call(&f.core, keep).await;
    assert!(kept.is_ok(), "{kept:?}");
    let head = lock(&f.forge.pushed).last().map(|p| p.1.clone());
    let head = head.unwrap_or_else(|| panic!("nothing pushed"));
    server(f, |p| p.head = head.clone());
    head
}

const STILL: &str =
    "Checks still fail on #1 after two fixes; nothing more goes to the agent by itself.";

#[tokio::test(start_paused = true)]
async fn a_failed_check_goes_to_the_lead_twice_then_the_board_says_so() {
    let turns = vec![vec![Step::Say("done")]; 4];
    let f = fx_in(turns, None).await;
    // The lead and its four parts run at once.
    ok(
        &f.core,
        json!({"method": "agents.set_limit", "params": {"limit": 6}}),
    )
    .await;
    ok(
        &f.core,
        json!({"method": "team.set_more", "params": {"project": "p1",
            "more": {"lands": "pull_request"}}}),
    )
    .await;
    assert!(keep(&f.core).await.is_ok());
    let task = TaskId("t1".into());
    super::super::ready(&f.core, &task).await;
    lock(&f.forge.logs).insert(7, "error: assertion failed at a.rs:3".into());

    // Failed on Ovra's head: the lead gets the log, once however often
    // the same head is read.
    server(&f, |p| p.checks = vec![check(CheckState::Failed)]);
    refresh(&f).await;
    refresh(&f).await;
    assert_eq!(logs_told(&f.core), 1);
    let said = told(&f.core);
    assert!(said.contains("assertion failed at a.rs:3"), "{said}");
    assert!(said.contains("<untrusted"), "CI output is framed: {said}");

    // The first fix lands and fails too: the second goes.
    a_fix_lands(&f, "v", "s3", "c.rs").await;
    refresh(&f).await;
    assert_eq!(logs_told(&f.core), 2);
    assert!(!board(&f.core).contains(&STILL.to_owned()));

    // The second fix fails as well: the person hears it, the agent no more.
    a_fix_lands(&f, "u", "s4", "d.rs").await;
    refresh(&f).await;
    refresh(&f).await;
    assert_eq!(logs_told(&f.core), 2);
    let on_board = board(&f.core);
    assert_eq!(
        on_board.iter().filter(|l| *l == STILL).count(),
        1,
        "{on_board:?}"
    );
    // A further push that fails too is not said again.
    a_fix_lands(&f, "x", "s5", "e.rs").await;
    refresh(&f).await;
    assert_eq!(logs_told(&f.core), 2);
    let again = board(&f.core);
    assert_eq!(again.iter().filter(|l| *l == STILL).count(), 1, "{again:?}");
}

#[tokio::test(start_paused = true)]
async fn a_head_that_passes_starts_the_count_again_and_a_draft_sends_nothing() {
    let turns = vec![vec![Step::Say("done")]; 3];
    let f = fx_in(turns, None).await;
    ok(
        &f.core,
        json!({"method": "team.set_more", "params": {"project": "p1",
            "more": {"lands": "pull_request"}}}),
    )
    .await;
    assert!(keep(&f.core).await.is_ok());
    // Still a draft: its failures are the task's own business.
    server(&f, |p| p.checks = vec![check(CheckState::Failed)]);
    refresh(&f).await;
    assert_eq!(logs_told(&f.core), 0);

    let task = TaskId("t1".into());
    super::super::ready(&f.core, &task).await;
    refresh(&f).await;
    assert_eq!(logs_told(&f.core), 1);
    a_fix_lands(&f, "v", "s3", "c.rs").await;
    refresh(&f).await;
    assert_eq!(logs_told(&f.core), 2);
    // That head passes on a re-run: the count starts again, so a failure
    // on the next head goes to the agent as a first one.
    server(&f, |p| p.checks = vec![check(CheckState::Passed)]);
    refresh(&f).await;
    a_fix_lands(&f, "u", "s4", "d.rs").await;
    server(&f, |p| p.checks = vec![check(CheckState::Failed)]);
    refresh(&f).await;
    assert_eq!(logs_told(&f.core), 3);
    let task_board = board(&f.core);
    assert!(!task_board.contains(&STILL.to_owned()), "{task_board:?}");
}
