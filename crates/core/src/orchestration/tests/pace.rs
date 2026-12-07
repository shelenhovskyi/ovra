//! A project's Pace and the computer's level
//! (`docs/specs/coordinator-setup.md` §4, §5).

use super::*;
use crate::protocol::levels::{AgentContext, AgentEffort, Level};

async fn set_pace(core: &Core, pace: &str) {
    ok(
        core,
        json!({"method": "team.set_pace", "params": {"project": "p1", "pace": pace}}),
    )
    .await;
}

async fn set_computer(core: &Core, computer: &str) {
    ok(
        core,
        json!({"method": "team.set_computer", "params": {"computer": computer}}),
    )
    .await;
}

fn opus_high() -> (Level, String) {
    (
        Level {
            model: Some(AgentModel::Opus),
            effort: Some(AgentEffort::High),
            context: AgentContext::Auto,
        },
        "A hard bug.".to_owned(),
    )
}

/// What the lead read first.
fn first_message(f: &Fx) -> String {
    f.agent
        .started
        .lock()
        .ok()
        .and_then(|s| s.first().map(|spec| spec.prompt.clone()))
        .unwrap_or_default()
}

#[tokio::test]
async fn economy_runs_two_parts_at_opus_medium_and_tells_the_lead() {
    let f = fx(say()).await;
    set_pace(&f.core, "economy").await;
    start_task(&f.core, 3).await;
    assert!(
        first_message(&f).contains("pace is Economy"),
        "{}",
        first_message(&f)
    );
    let boss = caller("s1", ToolRole::Coordinator);
    for name in ["one", "two"] {
        f.core
            .spawn_agent_at(
                &boss,
                name,
                None,
                "x",
                false,
                crate::Pick {
                    asked: Some(opus_high()),
                    template: None,
                },
            )
            .await
            .unwrap_or_else(|e| panic!("{e}"));
    }
    let levels: Vec<Level> = f
        .agent
        .started
        .lock()
        .map(|s| s.iter().skip(1).map(|spec| spec.level).collect())
        .unwrap_or_default();
    let held = Level {
        model: Some(AgentModel::Opus),
        effort: Some(AgentEffort::Medium),
        context: AgentContext::CompactEarly,
    };
    assert_eq!(levels, [held, held]);
    // The lead no one set runs at the ceiling, and Claude's own subagents
    // on Haiku everywhere; no advisor in Economy.
    let specs = f
        .agent
        .started
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
    assert_eq!(specs[0].level.model, Some(AgentModel::Opus));
    assert_eq!(specs[0].level.effort, Some(AgentEffort::Medium));
    for spec in &specs {
        assert_eq!(spec.helpers.subagents, Some(AgentModel::Haiku));
        assert_eq!(spec.helpers.advisor, None);
    }
    let third = f.core.spawn_agent(&boss, "three", "x", false).await;
    let err = third.err().map(|e| e.message).unwrap_or_default();
    assert!(err.contains("already runs 2 workers"), "{err}");
}

#[tokio::test]
async fn max_runs_parts_up_to_the_computers_limit() {
    let f = fx(say()).await;
    set_computer(&f.core, "most").await;
    set_pace(&f.core, "max").await;
    start_task(&f.core, 3).await;
    assert!(first_message(&f).contains("pace is Max"));
    let boss = caller("s1", ToolRole::Coordinator);
    for name in ["a", "b", "c", "d"] {
        let spawned = f.core.spawn_agent(&boss, name, "x", false).await;
        assert!(spawned.is_ok(), "{name}: {spawned:?}");
    }
    let (lead, part) = f
        .agent
        .started
        .lock()
        .map(|s| (s[0].level, s[1].level))
        .unwrap_or_default();
    let opus_high = Level {
        model: Some(AgentModel::Opus),
        effort: Some(AgentEffort::High),
        context: AgentContext::Auto,
    };
    assert_eq!(lead, opus_high, "Max runs a lead no one set on Opus, high");
    assert_eq!(
        part, opus_high,
        "a part the lead asks nothing of follows it"
    );
    let helpers = f
        .agent
        .started
        .lock()
        .map(|s| (s[0].helpers, s[1].helpers))
        .unwrap_or_default();
    assert_eq!(helpers.0.advisor, None, "the lead consults no advisor");
    assert_eq!(helpers.1.advisor, None, "a part on Opus needs none");
    assert_eq!(helpers.1.subagents, None);
}

#[tokio::test]
async fn lite_runs_one_part_at_a_time_on_sonnet() {
    let f = fx(say()).await;
    set_pace(&f.core, "lite").await;
    start_task(&f.core, 3).await;
    assert!(first_message(&f).contains("pace is Lite"));
    let boss = caller("s1", ToolRole::Coordinator);
    f.core
        .spawn_agent_at(
            &boss,
            "one",
            None,
            "x",
            false,
            crate::Pick {
                asked: Some(opus_high()),
                template: None,
            },
        )
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let specs = f
        .agent
        .started
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
    let sonnet_medium = |context| Level {
        model: Some(AgentModel::Sonnet),
        effort: Some(AgentEffort::Medium),
        context,
    };
    assert_eq!(specs[0].level, sonnet_medium(AgentContext::Auto));
    assert_eq!(specs[1].level, sonnet_medium(AgentContext::CompactEarly));
    assert_eq!(specs[1].helpers.subagents, Some(AgentModel::Haiku));
    let second = f.core.spawn_agent(&boss, "two", "x", false).await;
    let err = second.err().map(|e| e.message).unwrap_or_default();
    assert!(err.contains("already runs 1 worker"), "{err}");
}

#[tokio::test]
async fn ultra_runs_on_fable_and_on_opus_once_the_plan_has_none() {
    let f = fx(say()).await;
    set_pace(&f.core, "ultra").await;
    start_task(&f.core, 3).await;
    assert!(first_message(&f).contains("pace is Ultra"));
    let boss = caller("s1", ToolRole::Coordinator);
    let spawned = f.core.spawn_agent(&boss, "a", "x", false).await;
    assert!(spawned.is_ok(), "{spawned:?}");
    let fable_high = Level {
        model: Some(AgentModel::Fable),
        effort: Some(AgentEffort::High),
        context: AgentContext::Auto,
    };
    let (lead, part) = f
        .agent
        .started
        .lock()
        .map(|s| (s[0].level, s[1].level))
        .unwrap_or_default();
    assert_eq!((lead, part), (fable_high, fable_high));

    // A session found the plan runs no Fable: the next task runs as Max.
    crate::orchestration::fable_refused(&f.core);
    let pace = crate::orchestration::pace_of(&f.core, &ProjectId("p1".into()));
    assert_eq!(pace, crate::protocol::team::Pace::Max);
}

#[tokio::test]
async fn standard_says_nothing_to_the_lead() {
    let f = fx(say()).await;
    start_task(&f.core, 3).await;
    assert!(!first_message(&f).contains("pace"));
}

#[tokio::test]
async fn the_computer_level_sets_the_agent_limit_unless_the_person_chose_one() {
    let f = fx(say()).await;
    let mut rx = f.core.subscribe();
    let limit = |r: Response| match r {
        Response::Agents(AgentsResponse::Limit(l)) => (l.limit, l.default),
        other => panic!("unexpected {other:?}"),
    };
    assert_eq!(
        limit(ok(&f.core, json!({"method": "agents.limit"})).await),
        (3, 3)
    );
    set_computer(&f.core, "light").await;
    loop {
        match Core::next_event(&mut rx).await {
            Some(Event::Agents(AgentsEvent::LimitChanged(l))) => {
                assert_eq!((l.limit, l.default), (2, 2));
                break;
            }
            Some(_) => {}
            None => panic!("no LimitChanged"),
        }
    }
    assert_eq!(capacity(&f.core).await.limit, 2);
    set_computer(&f.core, "most").await;
    assert_eq!(
        limit(ok(&f.core, json!({"method": "agents.limit"})).await),
        (6, 6)
    );

    // The person's own number wins, until they pick a level again.
    let set = json!({"method": "agents.set_limit", "params": {"limit": 4}});
    ok(&f.core, set).await;
    assert_eq!(
        limit(ok(&f.core, json!({"method": "agents.limit"})).await),
        (4, 6)
    );
    set_computer(&f.core, "light").await;
    assert_eq!(
        limit(ok(&f.core, json!({"method": "agents.limit"})).await),
        (2, 2)
    );
    // Their number equal to the level's is no number of their own.
    let set = json!({"method": "agents.set_limit", "params": {"limit": 2}});
    ok(&f.core, set).await;
    let saved = f
        .core
        .project_store()
        .agent_settings()
        .ok()
        .and_then(|s| s.max_working);
    assert_eq!(saved, None);
}
