//! A task's access level is echoed by each of its sessions; nothing reads
//! it yet.

use super::*;
use crate::protocol::policy::AccessLevel;

async fn levels(core: &Core) -> Vec<(String, Option<AccessLevel>)> {
    let list = json!({"method": "agents.list", "params": {"project": "p1"}});
    match ok(core, list).await {
        Response::Agents(AgentsResponse::List(list)) => {
            list.into_iter().map(|s| (s.id.0, s.access)).collect()
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn a_tasks_level_shows_on_its_coordinator_and_its_workers() {
    let f = fx(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work", "access": "edit_files"}});
    ok(&f.core, start).await;
    let boss = caller("s1", ToolRole::Coordinator);
    let worker = f.core.spawn_agent(&boss, "w", "x", false).await;
    assert!(worker.is_ok());
    let edit = Some(AccessLevel::EditFiles);
    assert_eq!(
        levels(&f.core).await,
        [("s1".to_owned(), edit), ("s2".to_owned(), edit)]
    );
}

#[tokio::test]
async fn a_solo_tasks_level_shows_on_its_worker_and_none_means_the_projects() {
    let f = fx(say()).await;
    let solo = |access: Option<&str>| {
        let mut start = json!({"method": "orchestration.start", "params": {
            "project": "p1", "prompt": "fix the typo", "solo": true}});
        if let Some(access) = access {
            start["params"]["access"] = json!(access);
        }
        start
    };
    let full = call(&f.core, solo(Some("full_access"))).await;
    assert_eq!(code(full), ErrorCode::BadRequest);
    ok(&f.core, solo(Some("work_alone"))).await;
    ok(&f.core, solo(None)).await;
    assert_eq!(
        levels(&f.core).await,
        [
            ("s1".to_owned(), Some(AccessLevel::WorkAlone)),
            ("s2".to_owned(), None)
        ]
    );
}
