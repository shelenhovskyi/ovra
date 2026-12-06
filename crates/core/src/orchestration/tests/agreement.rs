//! An agreement the person accepts becomes the task's boundary: its items
//! are only what a grant, a browser's site, an Ovra tool or a push to the
//! parts' own branches can be, and each holds for the whole task
//! (`docs/specs/agreements.md`).

use super::*;
use crate::protocol::agents::Agreed;
use crate::protocol::board::{EntryBody, SettingsChange};

fn items(value: serde_json::Value) -> Vec<SettingsChange> {
    serde_json::from_value(value).unwrap_or_else(|e| panic!("{e}"))
}

/// A task in the sandbox with its coordinator `s1` and part `w` (`s2`).
async fn task_with_a_part() -> Fx {
    let f = fx_in_sandbox(say()).await;
    let start = json!({"method": "orchestration.start", "params": {
        "project": "p1", "prompt": "split the work"}});
    ok(&f.core, start).await;
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(f.core.spawn_agent(&boss, "w", "x", false).await.is_ok());
    f
}

#[tokio::test]
async fn an_agreement_holds_only_what_the_boundary_can_be_widened_by() {
    let f = task_with_a_part().await;
    let part = caller("s2", ToolRole::Worker);
    let proposed = items(json!([
        {"key": "folder", "path": crate::test_path!("/opt/sdk")},
        {"key": "folder", "path": crate::test_path!("/srv/sets"), "write": true},
        {"key": "site", "site": {"host": "docs.rs"}},
        {"key": "ovra_tool", "name": "simulator_launch"},
        {"key": "push_branch"},
    ]));
    let entry = f
        .core
        .board_propose_agreement(&part, proposed.clone(), "Build and check on the device")
        .unwrap_or_else(|e| panic!("{e}"));
    let EntryBody::Question { choices, .. } = entry.body else {
        panic!("not a question");
    };
    assert!(choices.agreement && choices.must_answer);
    assert_eq!(choices.settings, proposed);
    for refused in [
        json!([]),
        // Keys, a git folder, Ovra's own data, the project itself to write.
        json!([{"key": "folder", "path": crate::test_path!("/home/me/.ssh")}]),
        json!([{"key": "folder", "path": crate::test_path!("/work/a/.git")}]),
        json!([{"key": "folder", "path": crate::test_path!("/work/a"), "write": true}]),
        json!([{"key": "folder", "path": "datasets"}]),
        // A home folder or one holding it: the sandbox would refuse every command.
        json!([{"key": "folder", "path": crate::test_path!("/home/me")}]),
        json!([{"key": "folder", "path": crate::test_path!("/Users")}]),
        json!([{"key": "folder", "path": crate::test_path!("/root")}]),
        json!([{"key": "folder", "path": crate::test_path!("/opt/sdk\u{202e}")}]),
        // A site for commands, or one anyone can receive data on.
        json!([{"key": "site", "site": {"host": "docs.rs"}, "commands": true}]),
        json!([{"key": "site", "site": {"host": "gist.github.com"}}]),
        // Other settings are a settings request.
        json!([{"key": "task_access", "level": "bypass"}]),
        json!([{"key": "rule", "rule": {"tool": "Bash", "match": "npm test", "action": "auto"}}]),
        json!(vec![json!({"key": "push_branch"}); 9]),
    ] {
        let wanted = items(refused.clone());
        assert!(
            f.core.board_propose_agreement(&part, wanted, "x").is_err(),
            "{refused}"
        );
    }
    // A settings request never carries an agreement's own items.
    for smuggled in [
        json!([{"key": "push_branch"}]),
        json!([{"key": "ovra_tool", "name": "simulator_install"}]),
        json!([{"key": "folder", "path": crate::test_path!("/opt/sdk")}]),
    ] {
        let wanted = items(smuggled.clone());
        assert!(
            f.core.board_request_settings(&part, wanted, "x").is_err(),
            "{smuggled}"
        );
    }
    // Ovra's tools by a closed list.
    let unknown = json!([{"key": "ovra_tool", "name": "simulator_type_password"}]);
    assert!(serde_json::from_value::<Vec<SettingsChange>>(unknown).is_err());
}

#[tokio::test]
async fn an_agreed_folder_reaches_every_command_of_the_task() {
    let f = task_with_a_part().await;
    let part = caller("s2", ToolRole::Worker);
    let sdk = crate::test_path!("/opt/sdk");
    let proposed = items(json!([{"key": "folder", "path": sdk}]));
    assert!(f.core.board_propose_agreement(&part, proposed, "x").is_ok());
    // Agree applies each folder as the person, as the card does.
    let grant = json!({"method": "agents.grant", "params": {"session": "s2", "path": sdk}});
    ok(&f.core, grant).await;
    for id in ["s1", "s2"] {
        let grants = f
            .core
            .inner_sessions()
            .find(&SessionId(id.into()), |s| s.info().grants)
            .unwrap_or_default();
        assert_eq!(grants.len(), 1, "{id}");
    }
}

#[tokio::test]
async fn agreed_tools_hold_for_the_whole_task_and_later_parts() {
    let f = task_with_a_part().await;
    for item in [
        json!({"key": "push_branch"}),
        json!({"key": "ovra_tool", "name": "simulator_install"}),
        json!({"key": "push_branch"}),
    ] {
        let agree = json!({"method": "agents.agree", "params": {"session": "s2", "item": item}});
        ok(&f.core, agree).await;
    }
    let agreed = |id: &str| {
        f.core
            .inner_sessions()
            .find(&SessionId(id.into()), |s| s.info().agreed)
            .unwrap_or_default()
    };
    let expected = vec![
        Agreed::PushBranch,
        Agreed::OvraTool {
            name: crate::protocol::agents::AgreedTool::SimulatorInstall,
        },
    ];
    assert_eq!(agreed("s1"), expected);
    assert_eq!(agreed("s2"), expected);
    let boss = caller("s1", ToolRole::Coordinator);
    assert!(f.core.spawn_agent(&boss, "v", "y", false).await.is_ok());
    assert_eq!(agreed("s3"), expected);
}
