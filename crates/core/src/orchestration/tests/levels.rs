//! A task's model, effort and context (`docs/specs/model-effort.md`).

use super::*;
use crate::Pick;
use crate::protocol::levels::{AgentContext, AgentEffort, Level, LevelBy};

fn level(model: AgentModel, effort: AgentEffort) -> Level {
    Level {
        model: Some(model),
        effort: Some(effort),
        context: AgentContext::Auto,
    }
}

fn started(f: &Fx) -> Vec<Level> {
    f.agent
        .started
        .lock()
        .map(|s| s.iter().map(|spec| spec.level).collect())
        .unwrap_or_default()
}

fn pick(f: &Fx, session: &str) -> (Option<LevelBy>, Option<String>) {
    f.core
        .sessions()
        .find(&sid(session), |s| {
            let pick = s.info().pick;
            (pick.as_ref().map(|p| p.by), pick.and_then(|p| p.why))
        })
        .unwrap_or_else(|e| panic!("{e}"))
}

#[tokio::test]
async fn the_coordinator_picks_a_parts_level_and_why_under_the_ceiling() {
    let f = fx(say()).await;
    ok(
        &f.core,
        json!({"method": "orchestration.start", "params": {
            "project": "p1", "prompt": "split the work",
            "levels": {"cap": {"model": "sonnet", "effort": "high"}}}}),
    )
    .await;
    let boss = caller("s1", ToolRole::Coordinator);
    let opus = (
        level(AgentModel::Opus, AgentEffort::Max),
        "Security code: needs the careful model.".to_owned(),
    );
    let haiku = (
        level(AgentModel::Haiku, AgentEffort::Low),
        "A quick look-up.".to_owned(),
    );
    for (name, asked) in [("careful", opus), ("quick", haiku)] {
        f.core
            .spawn_agent_at(
                &boss,
                name,
                None,
                "x",
                false,
                Pick {
                    asked: Some(asked),
                    template: None,
                },
            )
            .await
            .unwrap_or_else(|e| panic!("{e}"));
    }
    assert_eq!(
        started(&f),
        [
            level(AgentModel::Sonnet, AgentEffort::High),
            level(AgentModel::Sonnet, AgentEffort::High),
            level(AgentModel::Haiku, AgentEffort::Low),
        ],
        "the coordinator runs at the ceiling, and a part above it is held there"
    );
    assert_eq!(pick(&f, "s1").0, Some(LevelBy::Cap));
    assert_eq!(
        pick(&f, "s2"),
        (
            Some(LevelBy::Cap),
            Some("Security code: needs the careful model.".into())
        )
    );
    assert_eq!(
        pick(&f, "s3"),
        (Some(LevelBy::Coordinator), Some("A quick look-up.".into()))
    );
}

#[tokio::test]
async fn the_persons_level_holds_for_every_part_and_reaches_running_ones() {
    let f = fx(say()).await;
    ok(
        &f.core,
        json!({"method": "orchestration.start", "params": {
            "project": "p1", "prompt": "split the work", "model": "haiku"}}),
    )
    .await;
    let boss = caller("s1", ToolRole::Coordinator);
    let opus = level(AgentModel::Opus, AgentEffort::Max);
    f.core
        .spawn_agent_at(
            &boss,
            "one",
            None,
            "x",
            false,
            Pick {
                asked: Some((opus, "hard".into())),
                template: None,
            },
        )
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let haiku = Level {
        model: Some(AgentModel::Haiku),
        ..Level::default()
    };
    assert_eq!(started(&f), [haiku, haiku], "the person's model wins");
    assert_eq!(pick(&f, "s2"), (Some(LevelBy::Person), None));

    let mut events = f.core.subscribe();
    let sonnet = Level {
        context: AgentContext::Long,
        ..level(AgentModel::Sonnet, AgentEffort::Medium)
    };
    ok(
        &f.core,
        json!({"method": "agents.set_level", "params": {"session": "s2", "level": sonnet}}),
    )
    .await;
    let mut told = Vec::new();
    while let Ok(event) = events.try_recv() {
        if let Event::Agents(AgentsEvent::Level { session, level, .. }) = event {
            told.push((session.0, level));
        }
    }
    assert_eq!(told, [("s1".into(), sonnet), ("s2".into(), sonnet)]);
    let asked: Vec<Level> = f.agent.levels.lock().map(|l| l.clone()).unwrap_or_default();
    assert!(asked.iter().all(|l| *l == sonnet) && !asked.is_empty());

    let long_haiku = json!({"method": "agents.set_level", "params": {"session": "s2",
        "level": {"model": "haiku", "context": "long"}}});
    assert_eq!(code(call(&f.core, long_haiku).await), ErrorCode::BadRequest);
    let gemini = json!({"method": "agents.start", "params": {"project": "p1",
        "agent": "gemini", "mode": "direct", "prompt": "x",
        "levels": {"fixed": {"effort": "low"}}}});
    assert_eq!(code(call(&f.core, gemini).await), ErrorCode::BadRequest);
}

#[tokio::test]
async fn a_fixed_level_that_fits_to_nothing_keeps_the_ceiling_for_the_parts() {
    let f = fx(say()).await;
    ok(
        &f.core,
        json!({"method": "orchestration.start", "params": {
            "project": "p1", "prompt": "split the work",
            "levels": {"fixed": {"context": "long"}, "cap": {"model": "haiku", "effort": "low"}}}}),
    )
    .await;
    let boss = caller("s1", ToolRole::Coordinator);
    let opus = (level(AgentModel::Opus, AgentEffort::Max), "hard".to_owned());
    f.core
        .spawn_agent_at(
            &boss,
            "one",
            None,
            "x",
            false,
            Pick {
                asked: Some(opus),
                template: None,
            },
        )
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let haiku_low = level(AgentModel::Haiku, AgentEffort::Low);
    assert_eq!(started(&f), [haiku_low, haiku_low]);
}

/// Owner 2026-12-05: a lead the account's default put on Haiku runs on
/// Sonnet; a part on Haiku, or a model someone chose, stays.
#[tokio::test]
async fn a_lead_started_on_the_accounts_haiku_goes_on_on_sonnet() {
    let f = fx(say()).await;
    start_task(&f.core, 3).await;
    let boss = caller("s1", ToolRole::Coordinator);
    f.core
        .spawn_agent(&boss, "w", "x", false)
        .await
        .unwrap_or_else(|e| panic!("{e}"));
    let on = |id: &str, model: &str| {
        let host = crate::agents::AgentHost::new(
            sid(id),
            ProjectId("p1".into()),
            f.core.inner_sessions(),
            f.core.sink(),
        );
        host.message(AgentMessage::Started {
            passport: crate::protocol::agents::SessionPassport {
                model: Some(model.into()),
                ..Default::default()
            },
        });
    };
    let model = |id: &str| {
        f.core
            .sessions()
            .find(&sid(id), |s| s.info().model)
            .unwrap_or_else(|e| panic!("{e}"))
    };
    // The pace gives a lead no one set a model; one with only an effort
    // chosen runs on the account's.
    for id in ["s1", "s2"] {
        let _ = f.core.sessions().find(&sid(id), |s| {
            s.set_level(crate::protocol::levels::Level::default(), None)
        });
    }
    on("s2", "claude-haiku-4-5");
    assert_eq!(model("s2"), None, "a part keeps the account's model");
    on("s1", "claude-sonnet-4-6");
    assert_eq!(model("s1"), None, "Sonnet is no reason to change");
    on("s1", "claude-haiku-4-5");
    assert_eq!(model("s1"), Some(AgentModel::Sonnet));
    assert_eq!(pick(&f, "s1").0, Some(LevelBy::Coordinator));
}
