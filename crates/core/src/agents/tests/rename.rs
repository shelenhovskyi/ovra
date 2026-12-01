//! `agents.rename`: the person names a task.

use super::*;

fn rename(title: &str) -> serde_json::Value {
    json!({"method": "agents.rename", "params": {"session": "s1", "title": title}})
}

#[tokio::test]
async fn a_task_keeps_its_new_name_and_every_client_hears_it() {
    let store = Arc::new(MemorySessions::default());
    let core = restartable(
        ScriptedAgent::new(vec![vec![Step::Say("hi")]]),
        &Arc::new(MemoryProjects::default()),
        &store,
    );
    project(&core).await;
    let mut rx = core.subscribe();
    ok(&core, start("go")).await;
    until(&mut rx, AgentStatus::Idle).await;

    ok(&core, rename("  Fix the login page\nand the rest")).await;
    loop {
        match Core::next_event(&mut rx).await {
            Some(Event::Agents(AgentsEvent::Renamed { session, title })) => {
                assert_eq!(session.0, "s1");
                assert_eq!(title, "Fix the login page");
                break;
            }
            Some(_) => {}
            None => panic!("core closed before the rename"),
        }
    }
    assert_eq!(sessions(&core).await[0].title, "Fix the login page");
    let kept = crate::services::SessionStore::load(store.as_ref(), 100).unwrap_or_default();
    assert_eq!(kept[0].0.info.title, "Fix the login page");

    assert_eq!(code(&core, rename(" \n ")).await, ErrorCode::BadRequest);
    let gone = json!({"method": "agents.rename", "params": {"session": "s9", "title": "x"}});
    assert_eq!(code(&core, gone).await, ErrorCode::NotFound);
    assert_eq!(sessions(&core).await[0].title, "Fix the login page");
}
