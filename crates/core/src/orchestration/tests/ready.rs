//! `ReviewItem::ready_ms`: since when an item waits for the person.

use super::*;

/// Later than any clock that is merely unset.
const RECENT_MS: u64 = 1_700_000_000_000;

#[tokio::test]
async fn a_direct_item_waits_from_the_end_of_its_turn() {
    let f = DirectFx::start().await;
    f.direct_writes("a.rs", "x\n").await;
    let direct = |items: Vec<ReviewItem>| {
        items
            .into_iter()
            .find(|i| i.mode == SessionMode::Direct)
            .unwrap_or_else(|| panic!("no direct item"))
    };
    // Its turn still runs: nothing waits for the person yet.
    assert_eq!(direct(reviews(&f.core).await).ready_ms, None);
    let item = idle_direct_item(&f).await;
    assert!(item.ready_ms.is_some_and(|ms| ms > RECENT_MS));
}

#[tokio::test]
async fn a_workers_item_waits_from_when_it_asked_for_review() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    start_task(&f.core, 3).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, "w", "x", false).await;
    let worker = worker.unwrap_or_else(|e| panic!("{e}"));
    until(&mut rx, "s2", AgentStatus::Idle).await;
    f.wt.put(&worker.worktree, "a.rs", "new\n");
    let idle = reviews(&f.core).await[0].ready_ms;
    assert!(idle.is_some_and(|ms| ms > RECENT_MS));
    let me = caller("s2", ToolRole::Worker);
    let asked = f.core.request_review(&me, None, "changed a.rs").await;
    let asked = asked.unwrap_or_else(|e| panic!("{e}")).ready_ms;
    assert!(asked >= idle);
    // A decision does not move it: the record says when it was ready.
    let keep = json!({"method": "review.approve", "params": {"id": "r1"}});
    let _ = call(&f.core, keep).await;
    assert_eq!(reviews(&f.core).await[0].ready_ms, asked);
}
