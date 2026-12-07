//! A phone applies what an agent asked the person for on its task's board,
//! and only that: a settings request's change or an agreement's item, while
//! the question is open, never Full access or Bypass (ADR 0014, amendment
//! 2026-12-07); any level with "Change access from the phone".

use super::*;
use crate::protocol::board::SettingsChange;

fn items(value: serde_json::Value) -> Vec<SettingsChange> {
    serde_json::from_value(value).unwrap_or_else(|e| panic!("{e}"))
}

async fn phone_call(
    phone: &crate::Client,
    json: serde_json::Value,
) -> Result<Response, ProtocolError> {
    let request: Request = serde_json::from_value(json).unwrap_or_else(|e| panic!("{e}"));
    phone.handle(request).await
}

#[tokio::test]
async fn a_phone_applies_only_what_an_open_question_asks_for() {
    let f = fx_in_sandbox(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work"}});
    ok(&f.core, start).await;
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(f.core.spawn_agent(&boss, "w", "x", false).await.is_ok());
    let phone = f.core.connect_phone("Pixel");
    let sdk = crate::test_path!("/opt/sdk");
    let grant = |write: bool| json!({"method": "agents.grant", "params": {"session": "s2", "path": sdk, "write": write}});
    let push = json!({"method": "agents.agree", "params": {
        "session": "s2", "item": {"key": "push_branch"}}});
    let access = |level: &str| json!({"method": "agents.set_access", "params": {"session": "s1", "level": level}});
    // Nothing asked yet: the phone changes nothing.
    for refused in [grant(false), push.clone(), access("work_alone")] {
        assert_eq!(
            code(phone_call(&phone, refused.clone()).await),
            ErrorCode::Forbidden,
            "{refused}"
        );
    }
    let part = caller("s2", ToolRole::Worker);
    let agreement = items(json!([{"key": "folder", "path": sdk}, {"key": "push_branch"}]));
    let asked = f
        .core
        .board_propose_agreement(&part, agreement, "Build on the device")
        .unwrap_or_else(|e| panic!("{e}"));
    let settings = items(json!([{"key": "task_access", "level": "work_alone"}]));
    assert!(f.core.board_request_settings(&part, settings, "x").is_ok());
    // More than asked: another folder, writing where reading was asked.
    let other = json!({"method": "agents.grant", "params": {"session": "s2", "path": crate::test_path!("/opt/other")}});
    for refused in [other, grant(true), access("auto")] {
        assert_eq!(
            code(phone_call(&phone, refused.clone()).await),
            ErrorCode::Forbidden,
            "{refused}"
        );
    }
    // Waiting requests are never run from here: each has its own card.
    let run = json!({"method": "agents.set_access", "params": {
        "session": "s1", "level": "work_alone", "run_waiting": ["r1"]}});
    assert_eq!(code(phone_call(&phone, run).await), ErrorCode::Forbidden);
    for allowed in [grant(false), push, access("work_alone")] {
        assert!(
            phone_call(&phone, allowed.clone()).await.is_ok(),
            "{allowed}"
        );
    }
    // Logged as the phone's.
    let phones: Vec<_> = audited(&f)
        .into_iter()
        .filter_map(|(_, e)| match e {
            AuditEvent::Granted { phone, .. }
            | AuditEvent::Agreed { phone, .. }
            | AuditEvent::AccessChanged { phone, .. } => Some(phone),
            _ => None,
        })
        .collect();
    assert!(
        phones.len() >= 3 && phones.iter().all(|p| p.as_deref() == Some("Pixel")),
        "{phones:?}"
    );
    // Answered, the question asks for nothing more.
    let answer = json!({"method": "board.answer", "params": {
        "task": "t1", "question": asked.id.0, "text": "Applied"}});
    assert!(phone_call(&phone, answer).await.is_ok());
    assert_eq!(
        code(phone_call(&phone, grant(false)).await),
        ErrorCode::Forbidden
    );
}

#[tokio::test]
async fn a_phone_never_sets_full_access_or_bypass_even_when_asked() {
    let f = fx_in_sandbox(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "x"}});
    ok(&f.core, start).await;
    let lead = caller("s1", ToolRole::Coordinator);
    let phone = f.core.connect_phone("Pixel");
    for level in ["full_access", "bypass"] {
        let settings = items(json!([{"key": "task_access", "level": level}]));
        // An agent may ask; the computer decides.
        let _ = f.core.board_request_settings(&lead, settings, "x");
        let set =
            json!({"method": "agents.set_access", "params": {"session": "s1", "level": level}});
        assert_eq!(
            code(phone_call(&phone, set).await),
            ErrorCode::Forbidden,
            "{level}"
        );
    }
}

#[tokio::test]
async fn with_change_access_from_the_phone_a_phone_sets_any_level_unasked() {
    let f = fx_in_sandbox(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "x"}});
    ok(&f.core, start).await;
    let phone = f.core.connect_phone("Pixel");
    let set = |level: &str| json!({"method": "agents.set_access", "params": {"session": "s1", "level": level}});
    // Only the computer turns the switch on.
    let on = json!({"method": "agents.set_access_switches", "params": {
        "phone_access": true, "machine_bypass": false, "machine_unsandboxed": false}});
    assert_eq!(
        code(phone_call(&phone, on.clone()).await),
        ErrorCode::Forbidden
    );
    ok(&f.core, on).await;
    let read = json!({"method": "agents.access_switches"});
    assert!(phone_call(&phone, read).await.is_ok());
    for level in ["bypass", "work_alone", "full_access"] {
        assert!(phone_call(&phone, set(level)).await.is_ok(), "{level}");
    }
    // Waiting requests still each have their own card.
    let run = json!({"method": "agents.set_access", "params": {
        "session": "s1", "level": "auto", "run_waiting": ["r1"]}});
    assert_eq!(code(phone_call(&phone, run).await), ErrorCode::Forbidden);
    let off = json!({"method": "agents.set_access_switches", "params": {
        "phone_access": false, "machine_bypass": false, "machine_unsandboxed": false}});
    ok(&f.core, off).await;
    assert_eq!(
        code(phone_call(&phone, set("auto")).await),
        ErrorCode::Forbidden
    );
}

#[tokio::test]
async fn a_phone_changes_only_the_asked_part_of_a_level() {
    let f = fx_in_sandbox(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "x"}});
    ok(&f.core, start).await;
    let lead = caller("s1", ToolRole::Coordinator);
    let phone = f.core.connect_phone("Pixel");
    let settings = items(json!([{"key": "effort", "effort": "high"}]));
    assert!(f.core.board_request_settings(&lead, settings, "x").is_ok());
    let level = |level: serde_json::Value| json!({"method": "agents.set_level", "params": {"session": "s1", "level": level}});
    let limit = |n: u32| json!({"method": "agents.set_limit", "params": {"limit": n}});
    let site = json!({"method": "browser.allow_site", "params": {
        "session": "s1", "site": {"host": "docs.rs"}}});
    for refused in [
        // The asked effort with another model or context.
        level(json!({"effort": "high", "model": "haiku"})),
        level(json!({"effort": "high", "context": "long"})),
        // Not asked for.
        limit(5),
        site.clone(),
    ] {
        assert_eq!(
            code(phone_call(&phone, refused.clone()).await),
            ErrorCode::Forbidden,
            "{refused}"
        );
    }
    assert!(
        phone_call(&phone, level(json!({"effort": "high", "model": "opus"})))
            .await
            .is_ok()
    );
    let more = items(
        json!([{"key": "agent_limit", "limit": 5}, {"key": "site", "site": {"host": "docs.rs"}}]),
    );
    assert!(f.core.board_request_settings(&lead, more, "x").is_ok());
    assert!(phone_call(&phone, limit(5)).await.is_ok());
    assert_eq!(
        code(phone_call(&phone, limit(6)).await),
        ErrorCode::Forbidden
    );
    // Let through by the companion; the fake core may refuse it otherwise.
    assert_ne!(code(phone_call(&phone, site).await), ErrorCode::Forbidden);
}

#[tokio::test]
async fn a_phone_never_moves_another_session_of_the_task_to_a_new_model() {
    let f = fx_in_sandbox(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work"}});
    ok(&f.core, start).await;
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(f.core.spawn_agent(&boss, "w", "x", false).await.is_ok());
    // The part runs another model than its lead.
    let sessions = f.core.inner_sessions();
    let level = crate::protocol::levels::Level {
        model: Some(crate::protocol::agents::AgentModel::Haiku),
        ..Default::default()
    };
    assert!(
        sessions
            .find(&sid("s2"), |s| s.set_level(level, None))
            .is_ok()
    );
    let part = caller("s2", ToolRole::Worker);
    let settings = items(json!([{"key": "effort", "effort": "high"}]));
    assert!(f.core.board_request_settings(&part, settings, "x").is_ok());
    let phone = f.core.connect_phone("Pixel");
    let set = json!({"method": "agents.set_level", "params": {"session": "s2",
        "level": {"effort": "high", "model": "haiku"}}});
    assert_eq!(code(phone_call(&phone, set).await), ErrorCode::Forbidden);
}
