//! Tasks that Ovra's quit cut off, continued after the restart
//! (`docs/specs/stuck-and-resume.md`).

use super::*;
use crate::protocol::agents::NotResumed;

/// A core over the same kept projects, sessions and worktrees.
struct Kept {
    projects: Arc<MemoryProjects>,
    sessions: Arc<crate::fakes::MemorySessions>,
    wt: Arc<MemoryWorktrees>,
}

impl Kept {
    fn build(&self) -> Core {
        Core::builder("test")
            .projects(self.projects.clone())
            .sessions(self.sessions.clone())
            .agents(Arc::new(ScriptedAgent::new(say())))
            .worktrees(self.wt.clone())
            .worktrees_dir(PathBuf::from(WORKTREES))
            .build()
    }
}

fn working(core: &Core, session: &str) {
    AgentHost::new(
        sid(session),
        ProjectId("p1".into()),
        core.inner_sessions(),
        core.sink(),
    )
    .status(AgentStatus::Working);
}

async fn listed(core: &Core) -> Vec<crate::protocol::agents::SessionInfo> {
    match ok(
        core,
        json!({"method": "agents.list", "params": {"project": "p1"}}),
    )
    .await
    {
        Response::Agents(AgentsResponse::List(list)) => list,
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn coordinators_go_first_and_what_finds_no_place_stays_cut_off() {
    let kept = Kept {
        projects: Arc::new(MemoryProjects::default()),
        sessions: Arc::new(crate::fakes::MemorySessions::default()),
        wt: Arc::new(MemoryWorktrees::default()),
    };
    kept.wt.put(ROOT, "a.rs", "one\n");
    let before = kept.build();
    ok(
        &before,
        json!({"method": "projects.add", "params": {"root": ROOT}}),
    )
    .await;
    let mut rx = before.subscribe();
    // Two tasks: s1 with worker s2, s3 with worker s4.
    for (boss, worker) in [("s1", "s2"), ("s3", "s4")] {
        start_task(&before, 3).await;
        until(&mut rx, boss, AgentStatus::Idle).await;
        let spawned = before
            .spawn_agent(&caller(boss, ToolRole::Coordinator), worker, "x", false)
            .await;
        spawned.unwrap_or_else(|e| panic!("{e}"));
        until(&mut rx, worker, AgentStatus::Idle).await;
    }
    for session in ["s1", "s2", "s3", "s4"] {
        working(&before, session);
    }
    drop(before);

    let after = kept.build();
    ok(
        &after,
        json!({"method": "agents.set_limit", "params": {"limit": 1}}),
    )
    .await;
    assert!(listed(&after).await.iter().all(|s| s.interrupted));
    let mut rx = after.subscribe();
    let answer = ok(
        &after,
        json!({"method": "agents.resume_interrupted", "params": {"project": "p1"}}),
    )
    .await;
    let Response::Agents(AgentsResponse::Resumed { resumed, left }) = answer else {
        panic!("unexpected {answer:?}");
    };
    assert_eq!(resumed, [sid("s1"), sid("s3"), sid("s2")]);
    let [NotResumed { session, reason }] = left.as_slice() else {
        panic!("unexpected {left:?}");
    };
    assert_eq!(session, &sid("s4"));
    assert!(reason.starts_with("every agent place"), "{reason}");
    // They start in that order too, and finish their turns.
    let mut started = Vec::new();
    let mut idle = 0;
    while idle < 3 {
        match Core::next_event(&mut rx).await {
            Some(Event::Agents(AgentsEvent::Status {
                session, status, ..
            })) => match status {
                AgentStatus::Starting => started.push(session),
                AgentStatus::Idle => idle += 1,
                _ => {}
            },
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
    assert_eq!(started, resumed);
    drop(after);

    // What could not go on can still, after another restart.
    let again = kept.build();
    let cut_off: Vec<_> = listed(&again)
        .await
        .into_iter()
        .filter(|s| s.interrupted)
        .map(|s| s.id)
        .collect();
    assert_eq!(cut_off, [sid("s4")]);
}

/// A task's lead `s1` with parts `s2` and `s3`, all three working when the
/// core went away; then a core over the same kept state.
async fn cut_mid_work(kept: &Kept, idle_lead: bool) -> Core {
    kept.wt.put(ROOT, "a.rs", "one\n");
    let before = kept.build();
    ok(
        &before,
        json!({"method": "projects.add", "params": {"root": ROOT}}),
    )
    .await;
    let mut rx = before.subscribe();
    start_task(&before, 3).await;
    until(&mut rx, "s1", AgentStatus::Idle).await;
    for part in ["s2", "s3"] {
        let spawned = before
            .spawn_agent(&caller("s1", ToolRole::Coordinator), part, "x", false)
            .await;
        spawned.unwrap_or_else(|e| panic!("{e}"));
        until(&mut rx, part, AgentStatus::Idle).await;
    }
    let at_work: &[&str] = if idle_lead {
        &["s2", "s3"]
    } else {
        &["s1", "s2", "s3"]
    };
    for session in at_work {
        working(&before, session);
    }
    drop(before);
    kept.build()
}

fn kept() -> Kept {
    Kept {
        projects: Arc::new(MemoryProjects::default()),
        sessions: Arc::new(crate::fakes::MemorySessions::default()),
        wt: Arc::new(MemoryWorktrees::default()),
    }
}

/// Waits until each of `sessions` started again and ended its turn.
async fn all_go_on(rx: &mut broadcast::Receiver<Event>, sessions: &[&str]) -> Vec<SessionId> {
    let mut started = Vec::new();
    let mut idle = std::collections::BTreeSet::new();
    while idle.len() < sessions.len() {
        match Core::next_event(rx).await {
            Some(Event::Agents(AgentsEvent::Status {
                session, status, ..
            })) if sessions.contains(&session.0.as_str()) => match status {
                AgentStatus::Starting => started.push(session),
                AgentStatus::Idle if started.contains(&session) => {
                    idle.insert(session);
                }
                _ => {}
            },
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
    started
}

#[tokio::test]
async fn a_lead_and_two_parts_cut_off_mid_work_all_go_on_after_the_start_without_presses() {
    let kept = kept();
    let after = cut_mid_work(&kept, false).await;
    let mut rx = after.subscribe();
    after.go_on_after_restart().await;
    let started = all_go_on(&mut rx, &["s1", "s2", "s3"]).await;
    // The lead first, so that its parts have someone to report to.
    assert_eq!(started, [sid("s1"), sid("s2"), sid("s3")]);
    assert!(listed(&after).await.iter().all(|s| !s.interrupted));
    // Each was told in Ovra's words where it stopped.
    let told = after
        .sessions()
        .find(&sid("s2"), |s| s.transcript())
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(told.iter().any(|m| matches!(m,
        AgentMessage::UserText { text, from: MessageFrom::Ovra, .. }
            if text.starts_with("Continued after Ovra closed"))));
}

#[tokio::test]
async fn parts_with_no_free_place_wait_for_one_and_a_lead_that_waited_hears_them() {
    let kept = kept();
    let after = cut_mid_work(&kept, true).await;
    ok(
        &after,
        json!({"method": "agents.set_limit", "params": {"limit": 1}}),
    )
    .await;
    let mut rx = after.subscribe();
    after.go_on_after_restart().await;
    // One place: s2 goes on, and its turn's end wakes the lead, which had
    // only waited for its parts when Ovra closed.
    all_go_on(&mut rx, &["s2", "s1"]).await;
    let waits = listed(&after).await;
    assert!(waits.iter().any(|s| s.id == sid("s3") && s.interrupted));
    // s2 stops: its place goes to s3.
    ok(
        &after,
        json!({"method": "agents.stop", "params": {"session": "s2"}}),
    )
    .await;
    all_go_on(&mut rx, &["s3"]).await;
}

#[tokio::test]
async fn only_what_the_last_run_cut_off_goes_on() {
    let kept = kept();
    // Cut off, and the core after it never went on with it.
    drop(cut_mid_work(&kept, false).await);
    let again = kept.build();
    let mut rx = again.subscribe();
    again.go_on_after_restart().await;
    assert!(
        listed(&again)
            .await
            .iter()
            .filter(|s| s.interrupted)
            .count()
            == 3
    );
    // Nothing started.
    loop {
        match rx.try_recv() {
            Ok(Event::Agents(AgentsEvent::Status { status, .. })) => {
                assert_ne!(status, AgentStatus::Starting);
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
}
