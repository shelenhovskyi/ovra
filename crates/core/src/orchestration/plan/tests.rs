use super::*;

fn applied(plan: &mut Plan, changes: &[Change]) -> Vec<String> {
    changes
        .iter()
        .filter_map(|c| changed_by(plan, c.clone()))
        .collect()
}

#[test]
fn labels_leave_the_reply_outside_code_blocks_at_most_six() {
    let (reply, changes) = planned(
        "Here is the plan.\nPLAN goal: Ship the beta\n`PLAN Done means: ten people use it`\n\
         PLAN stop: Login\nPLAN next: Login\nDROP Dark theme: not now\nPLAN mood: x\n\
         ```\nPLAN stop: quoted\n```\nPLAN done: Login\nPLAN stop: one too many",
    );
    assert_eq!(
        reply,
        "Here is the plan.\nPLAN mood: x\n```\nPLAN stop: quoted\n```"
    );
    assert_eq!(
        changes,
        [
            Change::Goal("Ship the beta".into()),
            Change::DoneMeans("ten people use it".into()),
            Change::Stop("Login".into()),
            Change::Now("Login".into()),
            Change::Drop("Dark theme".into(), "not now".into()),
            Change::Done("Login".into()),
        ]
    );
    assert_eq!(planned("No plan here.").1, []);
}

#[test]
fn stops_move_on_and_ideas_not_taken_go_to_the_current_stop() {
    let mut plan = Plan::default();
    let said = applied(
        &mut plan,
        &[
            Change::Goal("Ship the beta".into()),
            Change::Drop("Big rewrite".into(), "too slow".into()),
            Change::Stop("Login".into()),
            Change::Stop("Billing".into()),
            Change::Stop("login".into()),
            Change::Drop("OAuth".into(), "email is enough".into()),
            Change::Done("Login".into()),
            Change::Done("Nowhere".into()),
            Change::Goal("Ship the beta".into()),
        ],
    );
    assert_eq!(
        said,
        [
            "Goal: Ship the beta",
            "Not taken: Big rewrite. Why: too slow",
            "Added the stop \u{201c}Login\u{201d}",
            "Added the stop \u{201c}Billing\u{201d}",
            "Not taken: OAuth. Why: email is enough",
            "Done: \u{201c}Login\u{201d}",
        ]
    );
    let states: Vec<_> = plan.stops.iter().map(|s| s.state).collect();
    assert_eq!(states, [StopState::Done, StopState::Now]);
    assert_eq!(plan.not_taken[0].what, "Big rewrite");
    assert_eq!(plan.stops[0].not_taken[0].what, "OAuth");
    assert_eq!(applied(&mut plan, &[Change::Now("Login".into())]).len(), 1);
    let states: Vec<_> = plan.stops.iter().map(|s| s.state).collect();
    assert_eq!(states, [StopState::Now, StopState::Next]);
}

#[test]
fn the_file_reads_back_as_written_and_takes_the_person_s_edits() {
    let mut plan = Plan::default();
    applied(
        &mut plan,
        &[
            Change::Goal("Ship the beta".into()),
            Change::DoneMeans("ten people use it".into()),
            Change::Drop("Big rewrite".into(), "too slow".into()),
            Change::Stop("Login".into()),
            Change::Stop("Billing".into()),
            Change::Drop("OAuth".into(), "email \u{2014} enough".into()),
            Change::Drop("Magic \u{2014} links".into(), "later".into()),
        ],
    );
    plan.stops[0].tasks.push(PlanTask {
        task: TaskId("t3".into()),
        title: "Add the login form (fast)".into(),
    });
    let text = render(&plan);
    insta::assert_snapshot!(text);
    assert_eq!(parse(&text), plan);
    // The person's edit: a stop they marked done, a second "now" that is
    // not the first, a line Ovra does not know.
    let edited = text
        .replace("## Login (now)", "## Login (done)")
        .replace("## Billing (next)", "## Billing (now)\nsome words")
        + "\n## Launch (now)\n";
    let read = parse(&edited);
    let states: Vec<_> = read.stops.iter().map(|s| s.state).collect();
    assert_eq!(states, [StopState::Done, StopState::Now, StopState::Next]);
    assert_eq!(read.stops[0].tasks[0].title, "Add the login form (fast)");
}

#[test]
fn ideas_not_taken_keep_the_latest_fifty() {
    let mut plan = Plan::default();
    for n in 0..=NOT_TAKEN {
        changed_by(&mut plan, Change::Drop(format!("idea {n}"), "no".into()));
    }
    assert_eq!(plan.not_taken.len(), NOT_TAKEN);
    assert_eq!(plan.not_taken[0].what, "idea 1");
    let mut text = render(&plan);
    text.push_str("- Not taken: one more \u{2014} no\n");
    assert_eq!(parse(&text).not_taken.len(), NOT_TAKEN);
}
