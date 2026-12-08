//! Rework goes to the worker that did the work: it keeps what it read in
//! its own session, where a new worker would read everything again and
//! rewrite it (owner, 2026-12-08).

use super::*;

#[tokio::test]
async fn a_worker_its_lead_stopped_goes_on_with_the_leads_next_message() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    start_task(&f.core, 3).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f
        .core
        .spawn_agent(&boss, "slides", "make slides", false)
        .await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, "s2", AgentStatus::Idle).await;
    // The lead frees its place, then the person asks for a rework.
    assert!(f.core.stop_agent(&boss, &worker.session).is_ok());
    until(&mut rx, "s2", AgentStatus::Stopped).await;
    let sent = f
        .core
        .send_message(&boss, &worker.session, "redo slide 2")
        .await;
    assert!(sent.is_ok(), "{sent:?}");
    until(&mut rx, "s2", AgentStatus::Idle).await;
    let specs = f
        .agent
        .started
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
    let resumed = specs.last().cloned();
    assert_eq!(
        resumed.as_ref().map(|s| s.cwd.clone()),
        Some(PathBuf::from(&worker.worktree)),
        "in its own copy"
    );
    assert_eq!(
        specs.len(),
        3,
        "lead, the worker, the worker again; no new one"
    );

    // Once the person stops it, it stays stopped for the lead.
    let stop = json!({"method": "agents.stop", "params": {"session": "s2"}});
    ok(&f.core, stop).await;
    until(&mut rx, "s2", AgentStatus::Stopped).await;
    let again = f
        .core
        .send_message(&boss, &worker.session, "and slide 3")
        .await;
    assert_eq!(code(again), ErrorCode::Conflict);
}

#[tokio::test]
async fn a_stop_of_a_worker_the_person_stopped_gives_the_lead_nothing() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    start_task(&f.core, 3).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, "w", "x", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, "s2", AgentStatus::Idle).await;
    let stop = json!({"method": "agents.stop", "params": {"session": "s2"}});
    ok(&f.core, stop).await;
    until(&mut rx, "s2", AgentStatus::Stopped).await;
    // Its own stop afterwards does not make the person's stop its own.
    let _ = f.core.stop_agent(&boss, &worker.session);
    let resumed = f.core.send_message(&boss, &worker.session, "go on").await;
    assert_eq!(code(resumed), ErrorCode::Conflict);
}

#[tokio::test]
async fn a_new_worker_for_files_another_worker_holds_is_turned_to_it() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    start_task(&f.core, 3).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f
        .core
        .spawn_agent(&boss, "site", "make the site", false)
        .await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    let files = ["index.html".to_owned(), "styles/**".to_owned()];
    let claimed = f.core.board_claim(&boss, Some("site"), &files, "");
    assert!(claimed.is_ok(), "{claimed:?}");
    until(&mut rx, "s2", AgentStatus::Idle).await;

    let redo = f
        .core
        .spawn_check(&boss, "site-v2", &["styles/main.css".to_owned()]);
    let message = redo.err().map(|e| (e.code, e.message));
    assert!(
        message
            .as_ref()
            .is_some_and(|(c, m)| *c == ErrorCode::Conflict
                && m.starts_with("worker site already holds styles/")
                && m.contains("send_message")),
        "{message:?}"
    );
    // Other files, or none named, start a new worker as before.
    let other = f.core.spawn_check(&boss, "docs", &["README.md".to_owned()]);
    assert!(other.is_ok());
    assert!(f.core.spawn_check(&boss, "any", &[]).is_ok());
    // Only a lead asks.
    let me = caller("s2", ToolRole::Worker);
    assert_eq!(
        code(f.core.spawn_check(&me, "x", &files)),
        ErrorCode::Forbidden
    );

    // Stopped by its lead, it still holds them; stopped by the person, not.
    assert!(f.core.stop_agent(&boss, &worker.session).is_ok());
    until(&mut rx, "s2", AgentStatus::Stopped).await;
    let held = f.core.spawn_check(&boss, "site-v2", &files);
    assert_eq!(code(held), ErrorCode::Conflict);
    assert!(
        f.core
            .send_message(&boss, &worker.session, "go on")
            .await
            .is_ok()
    );
    until(&mut rx, "s2", AgentStatus::Idle).await;
    let stop = json!({"method": "agents.stop", "params": {"session": "s2"}});
    ok(&f.core, stop).await;
    until(&mut rx, "s2", AgentStatus::Stopped).await;
    assert!(f.core.spawn_check(&boss, "site-v2", &files).is_ok());
}
