use std::sync::Arc;

use ovra_core::fakes::FakeSandbox;
use serde_json::json;

use super::*;

fn spec(contain: bool) -> AgentSpec {
    AgentSpec {
        outside_sandbox: contain,
        contain_commands: contain,
        ..crate::launch::tests::spec()
    }
}

fn hook(command: &str, cwd: &str) -> Value {
    json!({
        "tool_name": "Bash",
        "cwd": cwd,
        "tool_input": {"command": command, "description": "d", "timeout": 5},
    })
}

#[test]
fn only_a_spec_that_contains_commands_gets_a_container() {
    let sandbox = Arc::new(FakeSandbox::available());
    assert!(Container::new(sandbox.clone(), &spec(false), None).is_none());
    assert!(Container::new(sandbox, &spec(true), None).is_some());
}

#[test]
fn a_command_runs_in_the_sandbox_with_no_agent_state_and_keeps_its_other_input() {
    let sandbox = Arc::new(FakeSandbox::available());
    let container = Container::new(sandbox.clone(), &spec(true), None)
        .unwrap_or_else(|| panic!("no container"));
    let input = container
        .wrap(&hook("echo 'it''s' > x", "/work/sub"), &[])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        input["command"],
        r#"cd '/work/sub' && exec /usr/bin/env 'OVRA_FAKE_SANDBOX=1' '/bin/sh' '-c' 'echo '\''it'\'''\''s'\'' > x'"#
    );
    assert_eq!(input["timeout"], 5);
    assert_eq!(input["description"], "d");
    let profiles = sandbox.wrapped.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(profiles.len(), 1);
    assert!(profiles[0].agent_state.is_none());
    assert_eq!(profiles[0].work_dir, std::path::Path::new("/work"));
}

#[test]
fn a_folder_outside_the_session_runs_the_command_in_the_session_folder() {
    let container = Container::new(Arc::new(FakeSandbox::available()), &spec(true), None)
        .unwrap_or_else(|| panic!("no container"));
    for cwd in ["/elsewhere", "/work/../etc", "relative"] {
        let input = container
            .wrap(&hook("ls", cwd), &[])
            .unwrap_or_else(|e| panic!("{e}"));
        let command = input["command"].as_str().unwrap_or_default();
        assert!(command.starts_with("cd '/work' && "), "{cwd}: {command}");
    }
}

#[test]
fn a_sandbox_that_cannot_wrap_refuses_the_command() {
    let sandbox = Arc::new(FakeSandbox {
        fails: true,
        ..FakeSandbox::available()
    });
    let container =
        Container::new(sandbox, &spec(true), None).unwrap_or_else(|| panic!("no container"));
    let refused = container.wrap(&hook("ls", "/work"), &[]);
    assert!(refused.is_err_and(|why| why.contains("could not run this command in the sandbox")));
}

#[test]
fn a_quote_closes_escapes_and_reopens() {
    assert_eq!(quote(OsStr::new("a 'b' $HOME")), r#"'a '\''b'\'' $HOME'"#);
}

#[test]
fn the_hook_allows_the_wrapped_command_or_refuses_it() {
    let container = Container::new(Arc::new(FakeSandbox::available()), &spec(true), None);
    let allowed = verdict(container.as_ref(), &hook("ls", "/work"), &[]).to_hook_output();
    insta::assert_json_snapshot!(allowed);
    let refused = verdict(None, &hook("ls", "/work"), &[]).to_hook_output();
    assert_eq!(refused["hookSpecificOutput"]["permissionDecision"], "deny");
    assert!(
        refused
            .to_string()
            .contains("cannot run this command in the sandbox")
    );
}

#[test]
fn the_tasks_grants_reach_each_command_and_change_nothing_else() {
    let sandbox = Arc::new(FakeSandbox::available());
    let container = Container::new(sandbox.clone(), &spec(true), None)
        .unwrap_or_else(|| panic!("no container"));
    let grants = [
        BoundaryGrant {
            path: "/data/sets".into(),
            write: false,
        },
        BoundaryGrant {
            path: "/out".into(),
            write: true,
        },
    ];
    for given in [&grants[..], &[]] {
        container
            .wrap(&hook("ls", "/work"), given)
            .unwrap_or_else(|e| panic!("{e}"));
    }
    let profiles = sandbox.wrapped.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(profiles[0].grants, grants);
    // Not as folders the sandbox would trust as given.
    assert!(profiles[0].read.is_empty() && profiles[0].write.is_empty());
    // Each command gets the grants as they are now: none, after a revoke.
    assert!(profiles[1].grants.is_empty());
}
