//! The person lets a task use a folder beyond its boundary: each contained
//! command gets it from then on, every session of the task holds it, and
//! keys or the whole disk are never given (`docs/specs/task-boundary.md`).

use super::access::started_with;
use super::*;
use crate::agents::BeforeTool;
use crate::fakes::FakeSandbox;
use crate::protocol::agents::BoundaryGrant;

async fn grants_of_a_command(host: &crate::agents::AgentHost) -> Vec<BoundaryGrant> {
    let request = crate::fakes::tool("Bash", json!({"command": "ls ~/datasets"}));
    match host.before_tool(None, &request).await {
        BeforeTool::Contain(grants) => grants,
        other => panic!("{other:?}"),
    }
}

// Grants reach contained commands, which run only on unix; the paths are unix ones.
#[cfg(unix)]
#[tokio::test]
async fn a_grant_reaches_the_next_command_until_it_is_taken_back() {
    let (core, _agent, audit) = started_with("full_access", FakeSandbox::available()).await;
    let host = host(&core);
    assert!(grants_of_a_command(&host).await.is_empty());
    let grant = json!({"method": "agents.grant",
        "params": {"session": "s1", "path": "/home/me/datasets/", "write": true}});
    ok(&core, grant.clone()).await;
    // Twice is the same grant, kept as written without its last slash.
    ok(&core, grant).await;
    let read = json!({"method": "agents.grant",
        "params": {"session": "s1", "path": "/opt/sdk"}});
    ok(&core, read).await;
    let expected = vec![
        BoundaryGrant {
            path: "/home/me/datasets".into(),
            write: true,
        },
        BoundaryGrant {
            path: "/opt/sdk".into(),
            write: false,
        },
    ];
    assert_eq!(grants_of_a_command(&host).await, expected);
    let listed = core
        .inner_sessions()
        .find(&crate::protocol::agents::SessionId("s1".into()), |s| {
            s.info().grants
        })
        .unwrap_or_default();
    assert_eq!(listed, expected);
    // Taken back as written when given, its last slash or not.
    let revoke = json!({"method": "agents.revoke",
        "params": {"session": "s1", "path": "/home/me/datasets/"}});
    ok(&core, revoke).await;
    assert_eq!(grants_of_a_command(&host).await, expected[1..]);
    // Each change is the person's line in the activity log.
    use crate::services::AuditLog;
    let mut kinds: Vec<_> = audit
        .list(
            &crate::protocol::projects::ProjectId("p1".into()),
            Default::default(),
            100,
        )
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| match e.event {
            crate::protocol::audit::AuditEvent::Granted { path, write, .. } => {
                Some(format!("granted {path} {write}"))
            }
            crate::protocol::audit::AuditEvent::Revoked { path, .. } => {
                Some(format!("revoked {path}"))
            }
            _ => None,
        })
        .collect();
    kinds.sort();
    assert_eq!(
        kinds,
        [
            // The same grant twice changes nothing the second time.
            "granted /home/me/datasets true",
            "granted /opt/sdk false",
            "revoked /home/me/datasets",
        ]
        .map(String::from),
        "{kinds:?}"
    );
}

#[tokio::test]
async fn keys_the_whole_disk_and_vague_paths_are_never_given() {
    let (core, _agent, _audit) = started_with("full_access", FakeSandbox::available()).await;
    let refused = [
        ("/", false),
        ("datasets", false),
        ("/home/me/../me/.ssh", false),
        ("/home/me/.ssh", false),
        ("/home/me/.aws/x", false),
        ("/home/me/.config/gh", false),
        ("/home/me/.config/glab-cli/config.yml", false),
        ("/home/me/Library/Application Support/glab-cli", false),
        ("/home/me/.claude-work", false),
        ("/home/me/.claude.json", false),
        ("/home/me/Library/Application Support/Google/Chrome", false),
        ("/home/me/code/app/.git", false),
        ("/home/me/code/app/.git/hooks", false),
        // Written: what runs as the person, the project and task copies.
        ("/home/me/.zshrc", true),
        ("/home/me/.local/bin", true),
        ("/home/me/Library/LaunchAgents", true),
        ("/work", true),
        ("/work/a", true),
        ("/work/a/src", true),
        ("/work/a/.ovra-copies/t2", true),
        ("/elsewhere/.ovra-copies/t1", true),
    ];
    for (path, write) in refused {
        let path = if path.starts_with('/') && cfg!(windows) {
            format!("C:{path}")
        } else {
            path.to_owned()
        };
        let grant = json!({"method": "agents.grant",
            "params": {"session": "s1", "path": path, "write": write}});
        assert!(
            call(&core, grant)
                .await
                .is_err_and(|e| e.code == crate::protocol::ErrorCode::BadRequest),
            "{path}"
        );
    }
    assert!(grants_of_a_command(&host(&core)).await.is_empty());
}

#[tokio::test]
async fn only_a_task_whose_commands_run_in_the_sandbox_is_given_folders() {
    let off = FakeSandbox {
        status: crate::services::SandboxStatus::Unavailable {
            reason: "off".into(),
        },
        ..FakeSandbox::available()
    };
    let (core, _agent, _audit) = started_with("work_alone", off).await;
    let grant = json!({"method": "agents.grant",
        "params": {"session": "s1", "path": "/opt/sdk"}});
    assert!(call(&core, grant).await.is_err());
}
