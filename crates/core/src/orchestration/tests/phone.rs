//! A phone applies what an agent asked the person for on its task's board,
//! and only that: a settings request's change or an agreement's item, while
//! the question is open, never Full access or Bypass (ADR 0014, amendment
//! 2026-12-07).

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
    for allowed in [grant(false), push, access("work_alone")] {
        assert!(
            phone_call(&phone, allowed.clone()).await.is_ok(),
            "{allowed}"
        );
    }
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
