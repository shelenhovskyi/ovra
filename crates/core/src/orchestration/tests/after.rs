//! A solo task that follows another one (`docs/specs/task-after-task.md`).

use super::*;
use crate::fakes::wait;
use crate::protocol::orchestration::AfterState;

fn solo(prompt: &str, after: serde_json::Value) -> serde_json::Value {
    json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": prompt, "solo": true, "after": after}})
}

async fn task_of(core: &Core, request: serde_json::Value) -> Task {
    match ok(core, request).await {
        Response::Orchestration(OrchestrationResponse::Task(task)) => *task,
        other => panic!("unexpected {other:?}"),
    }
}

async fn listed(core: &Core, id: &str) -> Task {
    let list = json!({"method": "orchestration.list", "params": {"project": "p1"}});
    let Response::Orchestration(OrchestrationResponse::List(tasks)) = ok(core, list).await else {
        panic!("no list");
    };
    tasks
        .into_iter()
        .find(|t| t.id.0 == id)
        .unwrap_or_else(|| panic!("no task {id}"))
}

/// A first solo task whose agent changed `a.rs` and is idle, waiting for review.
async fn first(f: &Fx, rx: &mut broadcast::Receiver<Event>) -> Task {
    let task = task_of(&f.core, solo("add a parser", json!(null))).await;
    let worker = &task.workers[0];
    until(rx, &worker.session.0, AgentStatus::Idle).await;
    f.wt.put(&worker.worktree, "a.rs", "one\nparser\n");
    task
}

fn item_of(items: &[ReviewItem], session: &SessionId) -> String {
    items
        .iter()
        .rev()
        .find(|i| &i.session == session)
        .map(|i| i.id.0.clone())
        .unwrap_or_else(|| panic!("no item of {}", session.0))
}

#[tokio::test]
async fn on_top_starts_from_the_first_tasks_work_and_keeps_only_after_it() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let first = first(&f, &mut rx).await;
    let after = json!({"task": first.id.0, "start": "on_top"});
    let next = task_of(&f.core, solo("test the parser", after)).await;
    assert_eq!(next.after_state, Some(AfterState::KeepFirst));
    let worker = next.workers[0].clone();
    until(&mut rx, &worker.session.0, AgentStatus::Idle).await;
    // Its copy holds the first task's change; its agent is told so.
    assert_eq!(
        f.wt.files(&worker.worktree).get("a.rs").map(String::as_str),
        Some("one\nparser\n")
    );
    let said = transcript(&f.core, &worker.session.0).await;
    assert!(
        said.iter().any(
            |m| matches!(m, AgentMessage::UserText { text, from: MessageFrom::Ovra, .. }
            if text.contains("earlier task"))
        ),
        "{said:?}"
    );
    f.wt.put(&worker.worktree, "test.rs", "check parser\n");

    // Its review shows only its own change, and waits for the first keep.
    let items = reviews(&f.core).await;
    let mine = items.iter().rev().find(|i| i.session == worker.session);
    let files: Vec<&str> = mine
        .map(|i| i.files.iter().map(|c| c.path.as_str()).collect())
        .unwrap_or_default();
    assert_eq!(files, ["test.rs"]);
    let keep_next = approval(&f.core, &item_of(&items, &worker.session), json!(null)).await;
    assert_eq!(
        code(call(&f.core, keep_next.clone()).await),
        ErrorCode::Conflict
    );

    let first_item = item_of(&items, &first.workers[0].session);
    ok(&f.core, approval(&f.core, &first_item, json!(null)).await).await;
    assert_eq!(listed(&f.core, &next.id.0).await.after_state, None);
    ok(
        &f.core,
        approval(&f.core, &item_of(&items, &worker.session), json!(null)).await,
    )
    .await;
    let main = f.wt.files(ROOT);
    assert_eq!(main.get("a.rs").map(String::as_str), Some("one\nparser\n"));
    assert_eq!(
        main.get("test.rs").map(String::as_str),
        Some("check parser\n")
    );
}

#[tokio::test]
async fn after_keep_waits_without_a_copy_and_starts_from_the_kept_project() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let first = first(&f, &mut rx).await;
    let after = json!({"task": first.id.0, "start": "after_keep"});
    let next = task_of(&f.core, solo("test the parser", after)).await;
    assert_eq!(next.after_state, Some(AfterState::Waits));
    let worker = next.workers[0].clone();
    assert!(!f.wt.has(&worker.worktree), "no copy while it waits");
    let status = f
        .core
        .sessions()
        .find(&worker.session, |s| s.status().clone());
    assert_eq!(status.ok(), Some(AgentStatus::Queued));

    // The person also saved a file of their own meanwhile.
    f.wt.put(ROOT, "notes.md", "mine\n");
    let items = reviews(&f.core).await;
    let first_item = item_of(&items, &first.workers[0].session);
    ok(&f.core, approval(&f.core, &first_item, json!(null)).await).await;
    until(&mut rx, &worker.session.0, AgentStatus::Idle).await;
    let copy = f.wt.files(&worker.worktree);
    assert_eq!(copy.get("a.rs").map(String::as_str), Some("one\nparser\n"));
    assert_eq!(copy.get("notes.md").map(String::as_str), Some("mine\n"));
    assert_eq!(listed(&f.core, &next.id.0).await.after_state, None);
    // Its review compares from that start: nothing of the first task shows.
    f.wt.put(&worker.worktree, "test.rs", "check parser\n");
    let items = reviews(&f.core).await;
    let mine = items.iter().rev().find(|i| i.session == worker.session);
    let files: Vec<&str> = mine
        .map(|i| i.files.iter().map(|c| c.path.as_str()).collect())
        .unwrap_or_default();
    assert_eq!(files, ["test.rs"]);
}

#[tokio::test]
async fn a_discarded_first_task_lets_the_waiting_one_start_from_the_project_or_go() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let first = first(&f, &mut rx).await;
    let after = json!({"task": first.id.0, "start": "after_keep"});
    let next = task_of(&f.core, solo("test the parser", after.clone())).await;
    let other = task_of(&f.core, solo("document the parser", after)).await;
    let items = reviews(&f.core).await;
    let id = item_of(&items, &first.workers[0].session);
    ok(
        &f.core,
        json!({"method": "review.reject", "params": {"id": id}}),
    )
    .await;
    assert_eq!(
        listed(&f.core, &next.id.0).await.after_state,
        Some(AfterState::Discarded)
    );
    let worker = next.workers[0].clone();
    assert!(
        !f.wt.has(&worker.worktree),
        "a discarded first task starts nothing"
    );

    let unlink = |task: &str, drop: bool| json!({"method": "orchestration.unlink", "params": {"task": task, "drop": drop}});
    let started = task_of(&f.core, unlink(&next.id.0, false)).await;
    assert_eq!(
        (started.id.clone(), started.after_state),
        (next.id.clone(), None)
    );
    until(&mut rx, &worker.session.0, AgentStatus::Idle).await;
    assert_eq!(
        f.wt.files(&worker.worktree).get("a.rs").map(String::as_str),
        Some("one\n"),
        "from the project, without the discarded work"
    );

    let dropped = task_of(&f.core, unlink(&other.id.0, true)).await;
    assert_eq!(dropped.after_state, None);
    let gone = &other.workers[0].session;
    let status = f.core.sessions().find(gone, |s| s.status().clone());
    assert_eq!(status.ok(), Some(AgentStatus::Stopped));
    assert!(!f.wt.has(&other.workers[0].worktree));
    // Done is done.
    assert_eq!(
        code(call(&f.core, unlink(&next.id.0, true)).await),
        ErrorCode::Conflict
    );
}

#[tokio::test]
async fn an_on_top_task_of_a_discarded_one_starts_again_from_the_project() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let first = first(&f, &mut rx).await;
    let after = json!({"task": first.id.0, "start": "on_top"});
    let next = task_of(&f.core, solo("test the parser", after)).await;
    let old = next.workers[0].clone();
    until(&mut rx, &old.session.0, AgentStatus::Idle).await;
    let items = reviews(&f.core).await;
    let id = item_of(&items, &first.workers[0].session);
    ok(
        &f.core,
        json!({"method": "review.reject", "params": {"id": id}}),
    )
    .await;
    let unlink = json!({"method": "orchestration.unlink", "params": {"task": next.id.0}});
    let again = task_of(&f.core, unlink).await;
    assert_ne!(again.id, next.id);
    assert_eq!(again.after, None);
    let worker = again.workers[0].clone();
    until(&mut rx, &worker.session.0, AgentStatus::Idle).await;
    let said = transcript(&f.core, &worker.session.0).await;
    assert!(
        matches!(said.first(), Some(AgentMessage::UserText { text, from: MessageFrom::Person, .. }) if text == "test the parser"),
        "{said:?}"
    );
    assert_eq!(
        f.wt.files(&worker.worktree).get("a.rs").map(String::as_str),
        Some("one\n")
    );
    // The old one is dropped once the new one started.
    wait::until("the old worker stopped", || {
        f.core
            .sessions()
            .find(&old.session, |s| s.status().clone())
            .ok()
            == Some(AgentStatus::Stopped)
    })
    .await;
}

#[tokio::test]
async fn only_a_solo_first_task_of_the_project_can_be_followed() {
    let f = fx(say()).await;
    let split = start_task(&f.core, 1).await;
    let refused = |task: &str| solo("next", json!({"task": task, "start": "on_top"}));
    assert_eq!(
        code(call(&f.core, refused(&split.id.0)).await),
        ErrorCode::BadRequest
    );
    assert_eq!(
        code(call(&f.core, refused("t99")).await),
        ErrorCode::NotFound
    );
    let mut rx = f.core.subscribe();
    let first = first(&f, &mut rx).await;
    let mut with_repos = refused(&first.id.0);
    with_repos["params"]["repos"] = json!(["p2"]);
    assert_eq!(code(call(&f.core, with_repos).await), ErrorCode::BadRequest);
    // A task that still waits for another cannot be followed itself.
    let after = json!({"task": first.id.0, "start": "after_keep"});
    let waiting = task_of(&f.core, solo("test it", after)).await;
    assert_eq!(
        code(call(&f.core, refused(&waiting.id.0)).await),
        ErrorCode::BadRequest
    );
}

#[tokio::test]
async fn on_top_waits_while_the_first_task_changed_protected_files() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let first = first(&f, &mut rx).await;
    f.wt.put(&first.workers[0].worktree, ".envrc", "export X=1\n");
    let on_top = solo("next", json!({"task": first.id.0, "start": "on_top"}));
    assert_eq!(code(call(&f.core, on_top).await), ErrorCode::Conflict);
    // After its keep the person has seen them: waiting for it is fine.
    let after_keep = solo("next", json!({"task": first.id.0, "start": "after_keep"}));
    assert!(call(&f.core, after_keep).await.is_ok());
}

#[tokio::test]
async fn a_first_task_that_ended_without_changes_counts_as_discarded() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let first = task_of(&f.core, solo("add a parser", json!(null))).await;
    let worker = first.workers[0].clone();
    until(&mut rx, &worker.session.0, AgentStatus::Idle).await;
    let after = json!({"task": first.id.0, "start": "on_top"});
    let next = task_of(&f.core, solo("test the parser", after)).await;
    ok(
        &f.core,
        json!({"method": "orchestration.stop", "params": {"task": first.id.0}}),
    )
    .await;
    until(&mut rx, &worker.session.0, AgentStatus::Stopped).await;
    // The one on top is not stuck, and the copy goes with nothing to decide.
    assert_eq!(
        listed(&f.core, &next.id.0).await.after_state,
        Some(AfterState::Discarded)
    );
    wait::until("its copy gone", || !f.wt.has(&worker.worktree)).await;
}

#[tokio::test]
async fn a_waiting_task_cut_off_by_a_restart_starts_again_once_the_first_is_kept() {
    let projects = Arc::new(MemoryProjects::default());
    let kept = Arc::new(crate::fakes::MemorySessions::default());
    let wt = Arc::new(MemoryWorktrees::default());
    wt.put(ROOT, "a.rs", "one\n");
    let build = || {
        Core::builder("test")
            .projects(projects.clone())
            .sessions(kept.clone())
            .agents(Arc::new(ScriptedAgent::new(say())))
            .worktrees(wt.clone())
            .worktrees_dir(PathBuf::from(WORKTREES))
            .build()
    };
    let before = build();
    ok(
        &before,
        json!({"method": "projects.add", "params": {"root": ROOT}}),
    )
    .await;
    let mut rx = before.subscribe();
    let first = task_of(&before, solo("add a parser", json!(null))).await;
    until(&mut rx, &first.workers[0].session.0, AgentStatus::Idle).await;
    wt.put(&first.workers[0].worktree, "a.rs", "one\nparser\n");
    let after = json!({"task": first.id.0, "start": "after_keep"});
    let next = task_of(&before, solo("test the parser", after)).await;
    drop(before);

    let core = build();
    let mut rx = core.subscribe();
    let items = reviews(&core).await;
    let first_item = item_of(&items, &first.workers[0].session);
    ok(&core, approval(&core, &first_item, json!(null)).await).await;
    let Response::Orchestration(OrchestrationResponse::List(tasks)) = ok(
        &core,
        json!({"method": "orchestration.list", "params": {"project": "p1"}}),
    )
    .await
    else {
        panic!("no list");
    };
    let again = tasks
        .iter()
        .find(|t| t.id != first.id && t.id != next.id)
        .unwrap_or_else(|| panic!("no new task: {tasks:?}"));
    let worker = again.workers[0].clone();
    until(&mut rx, &worker.session.0, AgentStatus::Idle).await;
    let said = transcript(&core, &worker.session.0).await;
    assert!(
        said.iter().any(|m| matches!(m, AgentMessage::UserText { text, from: MessageFrom::Person, .. } if text == "test the parser")),
        "{said:?}"
    );
    assert_eq!(
        wt.files(&worker.worktree).get("a.rs").map(String::as_str),
        Some("one\nparser\n")
    );
}

#[tokio::test]
async fn a_decision_on_the_first_task_tells_clients_of_the_ones_that_follow() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let first = first(&f, &mut rx).await;
    let after = json!({"task": first.id.0, "start": "after_keep"});
    let next = task_of(&f.core, solo("test the parser", after)).await;
    let items = reviews(&f.core).await;
    let id = item_of(&items, &first.workers[0].session);
    let mut rx = f.core.subscribe();
    ok(
        &f.core,
        json!({"method": "review.reject", "params": {"id": id}}),
    )
    .await;
    let mut told = false;
    while let Ok(event) = rx.try_recv() {
        told |= matches!(event, Event::Orchestration(OrchestrationEvent::Changed { task, .. }) if task == next.id);
    }
    assert!(told);
}

#[tokio::test]
async fn on_top_is_refused_while_the_first_task_is_partly_kept() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let first = first(&f, &mut rx).await;
    f.wt.put(&first.workers[0].worktree, ".envrc", "export X=1\n");
    let items = reviews(&f.core).await;
    let item = item_of(&items, &first.workers[0].session);
    // Kept without its protected file: that one still waits in its copy.
    ok(&f.core, approval(&f.core, &item, json!(null)).await).await;
    let on_top = solo("next", json!({"task": first.id.0, "start": "on_top"}));
    assert_eq!(code(call(&f.core, on_top).await), ErrorCode::Conflict);
}

#[tokio::test]
async fn a_waiting_task_the_person_stopped_does_not_start_on_keep() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let first = first(&f, &mut rx).await;
    let after = json!({"task": first.id.0, "start": "after_keep"});
    let next = task_of(&f.core, solo("test the parser", after)).await;
    ok(
        &f.core,
        json!({"method": "orchestration.stop", "params": {"task": next.id.0}}),
    )
    .await;
    let items = reviews(&f.core).await;
    let first_item = item_of(&items, &first.workers[0].session);
    ok(&f.core, approval(&f.core, &first_item, json!(null)).await).await;
    let Response::Orchestration(OrchestrationResponse::List(tasks)) = ok(
        &f.core,
        json!({"method": "orchestration.list", "params": {"project": "p1"}}),
    )
    .await
    else {
        panic!("no list");
    };
    assert_eq!(tasks.len(), 2, "{tasks:?}");
    assert!(!f.wt.has(&next.workers[0].worktree));
}

#[tokio::test]
async fn on_top_waits_until_the_first_agent_settles() {
    let bash = Step::Use {
        tool: "Bash",
        input: json!({"command": "npm test"}),
    };
    let f = fx(vec![vec![bash]]).await;
    let mut rx = f.core.subscribe();
    let first = task_of(&f.core, solo("add a parser", json!(null))).await;
    let session = first.workers[0].session.clone();
    until(&mut rx, &session.0, AgentStatus::WaitingForApproval).await;
    let on_top = || solo("next", json!({"task": first.id.0, "start": "on_top"}));
    assert_eq!(code(call(&f.core, on_top()).await), ErrorCode::Conflict);
    ok(
        &f.core,
        json!({"method": "orchestration.stop", "params": {"task": first.id.0}}),
    )
    .await;
    until(&mut rx, &session.0, AgentStatus::Stopped).await;
    // Settled: what the snapshot takes is what the check read.
    let err = call(&f.core, on_top()).await.err();
    assert_eq!(err.map(|e| e.code), None);
}

#[tokio::test]
async fn on_top_of_a_task_kept_with_its_protected_files_is_fine() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let first = first(&f, &mut rx).await;
    f.wt.put(&first.workers[0].worktree, ".envrc", "export X=1\n");
    let items = reviews(&f.core).await;
    let item = item_of(&items, &first.workers[0].session);
    let mut keep = approval(&f.core, &item, json!(null)).await;
    keep["params"]["include_protected"] = json!(true);
    ok(&f.core, keep).await;
    let on_top = solo("next", json!({"task": first.id.0, "start": "on_top"}));
    assert!(call(&f.core, on_top).await.is_ok());
}

#[tokio::test]
async fn a_follower_hears_when_the_review_of_its_first_task_s_vanished_copy_goes() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let first = first(&f, &mut rx).await;
    let worker = first.workers[0].clone();
    let after = json!({"task": first.id.0, "start": "after_keep"});
    let next = task_of(&f.core, solo("test the parser", after)).await;
    let _ = reviews(&f.core).await;
    // Its change went away and an Ovra before this one removed its copy,
    // leaving its item open.
    f.wt.put(&worker.worktree, "a.rs", "one\n");
    ok(
        &f.core,
        json!({"method": "agents.stop", "params": {"session": worker.session.0}}),
    )
    .await;
    until(&mut rx, &worker.session.0, AgentStatus::Stopped).await;
    crate::orchestration::tasks::mark_cleaned(&f.core, &worker.session);
    f.wt.vanish(&worker.worktree);

    let mut events = f.core.subscribe();
    crate::orchestration::tasks::tidy(
        &f.core,
        crate::agents::now_ms() + crate::orchestration::tasks::LEFT_ALONE_MS,
    )
    .await;
    let mut heard = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let Event::Orchestration(OrchestrationEvent::Changed { task, .. }) = event {
            heard.push(task.0);
        }
    }
    assert!(heard.contains(&first.id.0), "{heard:?}");
    assert!(heard.contains(&next.id.0), "{heard:?}");
}
