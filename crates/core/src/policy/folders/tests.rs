use std::path::Path;

use serde_json::json;

use super::{READ_FOLDER, WRITE_FOLDER, decide, offered, readable, refused, with_read_only};
use crate::protocol::policy::{Policy, PolicyAction, PolicyRule};

const WORK: &str = "/Users/me/Projects/app";
const DOCS: &str = "/Users/me/Projects/docs";

fn rule(tool: &str, folder: &str, action: PolicyAction) -> PolicyRule {
    PolicyRule {
        tool: tool.into(),
        pattern: Some(folder.into()),
        action,
        exact: false,
        from_approval: false,
        added_ms: None,
    }
}

fn judge(policy: &Policy, tool: &str, input: serde_json::Value, counts: bool) -> String {
    let call = crate::fakes::tool(tool, input).call;
    match decide(policy, &call, Path::new(WORK), counts) {
        Some((action, rule)) => format!("{action:?} {rule}"),
        None => "ask".into(),
    }
}

#[test]
fn only_plain_folders_below_the_home_folder_can_be_named() {
    for folder in [
        DOCS,
        "/srv/data/docs",
        "/var/home/me/docs",
        "/Volumes/Disk/docs",
    ] {
        assert_eq!(
            refused(&rule(READ_FOLDER, folder, PolicyAction::Auto)),
            None,
            "{folder}"
        );
    }
    for folder in [
        "/",
        "/Users/me",
        "docs",
        "/Users/me/.ssh",
        "/Users/me/Projects/../.ssh",
        "/Users/me/Projects/*",
        "/Users/me/Projects/docs/",
        "/Users/me/./Projects/docs",
        "/Users/me/Projects/docs/.",
        // Sockets that lead out of the sandbox, the system's own folders.
        "/run/user/1000",
        "/var/run/user/1000",
        "/proc/self/root",
        "/dev/shm/x",
        "/tmp/a/b",
        "/etc/ssl/certs",
        "/usr/local/share",
        "/private/var/folders",
        "/var/lib/docker",
        // A home folder elsewhere, apps' settings and logins in one.
        "/var/home/me",
        "/Users/me/Library/Keychains",
        "/Users/me/Projects/LIBRARY",
        "/Users/me/AppData/Roaming",
        "/Users/me/Pro$jects/docs",
        "/Users/me/~/docs",
    ] {
        assert!(
            refused(&rule(READ_FOLDER, folder, PolicyAction::Auto)).is_some(),
            "{folder}"
        );
    }
    assert!(refused(&rule(READ_FOLDER, DOCS, PolicyAction::Deny)).is_some());
    assert!(refused(&rule(READ_FOLDER, DOCS, PolicyAction::Ask)).is_some());
    let mut exact = rule(WRITE_FOLDER, DOCS, PolicyAction::Auto);
    exact.exact = true;
    assert!(refused(&exact).is_some());
    let mut bare = rule(READ_FOLDER, DOCS, PolicyAction::Auto);
    bare.pattern = None;
    assert!(refused(&bare).is_some());
    assert!(refused(&rule(WRITE_FOLDER, DOCS, PolicyAction::Ask)).is_some());
    assert_eq!(refused(&rule(WRITE_FOLDER, DOCS, PolicyAction::Deny)), None);
}

#[test]
fn the_three_levels_read_ask_and_write_as_named() {
    let read_only = Policy {
        rules: vec![
            rule(READ_FOLDER, DOCS, PolicyAction::Auto),
            rule(WRITE_FOLDER, DOCS, PolicyAction::Deny),
        ],
        ..Policy::default()
    };
    let ask_to_write = Policy {
        rules: vec![rule(READ_FOLDER, DOCS, PolicyAction::Auto)],
        ..Policy::default()
    };
    let read_write = Policy {
        rules: vec![
            rule(READ_FOLDER, DOCS, PolicyAction::Auto),
            rule(WRITE_FOLDER, DOCS, PolicyAction::Auto),
        ],
        ..Policy::default()
    };
    let read = || json!({"file_path": format!("{DOCS}/a.md")});
    let glob = || json!({"pattern": "**/*.md", "path": format!("{DOCS}/docs")});
    let edit =
        || json!({"file_path": format!("{DOCS}/a.md"), "old_string": "a", "new_string": "b"});
    for policy in [&read_only, &ask_to_write, &read_write] {
        assert_eq!(
            judge(policy, "Read", read(), true),
            format!("Auto ReadFolder({DOCS})")
        );
        assert_eq!(
            judge(policy, "Glob", glob(), true),
            format!("Auto ReadFolder({DOCS})")
        );
        // Not where auto rules do not count.
        assert_eq!(judge(policy, "Read", read(), false), "ask");
    }
    assert_eq!(
        judge(&read_only, "Edit", edit(), false),
        format!("Deny WriteFolder({DOCS})")
    );
    assert_eq!(judge(&ask_to_write, "Edit", edit(), true), "ask");
    assert_eq!(
        judge(&read_write, "Edit", edit(), true),
        format!("Auto WriteFolder({DOCS})")
    );
    // Never beside it, in a hidden or protected place, or a file that says what runs.
    let elsewhere = json!({"file_path": "/Users/me/Projects/docs-old/a.md"});
    assert_eq!(judge(&read_write, "Read", elsewhere, true), "ask");
    let git = json!({"file_path": format!("{DOCS}/.git/config")});
    assert_eq!(judge(&read_write, "Read", git, true), "ask");
    let make =
        json!({"file_path": format!("{DOCS}/Makefile"), "old_string": "a", "new_string": "b"});
    assert_eq!(judge(&read_write, "Edit", make, true), "ask");
}

#[test]
fn a_folder_rule_never_covers_hidden_names_settings_or_what_runs_at_any_depth() {
    let read_write = Policy {
        rules: vec![
            rule(READ_FOLDER, DOCS, PolicyAction::Auto),
            rule(WRITE_FOLDER, DOCS, PolicyAction::Auto),
        ],
        ..Policy::default()
    };
    for path in [
        "home/.ssh/id_rsa",
        "api/.aws/credentials",
        "api/.config/gh/hosts.yml",
        "Library/Keychains/login.keychain-db",
        "AppData/Roaming/x",
    ] {
        let read = json!({"file_path": format!("{DOCS}/{path}")});
        assert_eq!(judge(&read_write, "Read", read, true), "ask", "{path}");
    }
    for path in [
        "api/.mcp.json",
        "api/.vscode/tasks.json",
        "api/.github/workflows/ci.yml",
        "api/.husky/pre-commit",
        "api/Jenkinsfile",
        "api/package.json",
        "api/Makefile",
        "api/AGENTS.md",
        "api/CLAUDE.md",
        "api/AGENTS.md.",
        "api/PACKAG~1.JSO",
    ] {
        let edit =
            json!({"file_path": format!("{DOCS}/{path}"), "old_string": "a", "new_string": "b"});
        assert_eq!(judge(&read_write, "Edit", edit, true), "ask", "{path}");
    }
    let fine =
        json!({"file_path": format!("{DOCS}/api/notes.md"), "old_string": "a", "new_string": "b"});
    assert_eq!(
        judge(&read_write, "Edit", fine, true),
        format!("Auto WriteFolder({DOCS})")
    );
}

#[test]
fn a_write_deny_holds_for_a_delete_or_move_with_any_path_in_the_folder() {
    let read_only = Policy {
        rules: vec![
            rule(READ_FOLDER, DOCS, PolicyAction::Auto),
            rule(WRITE_FOLDER, DOCS, PolicyAction::Deny),
        ],
        ..Policy::default()
    };
    for kind in [
        crate::protocol::agents::ToolKind::Delete,
        crate::protocol::agents::ToolKind::Move,
    ] {
        let mut call = crate::fakes::tool("Read", json!({"file_path": "a.md"})).call;
        call.kind = kind;
        call.paths = vec![format!("{WORK}/a.md"), format!("{DOCS}/a.md")];
        assert_eq!(
            decide(&read_only, &call, Path::new(WORK), false).map(|(a, _)| a),
            Some(PolicyAction::Deny)
        );
    }
}

#[test]
fn the_persons_rules_come_before_a_folder_and_a_deny_holds_across_repositories() {
    let mut policy = Policy {
        rules: vec![
            rule(READ_FOLDER, DOCS, PolicyAction::Auto),
            rule(WRITE_FOLDER, DOCS, PolicyAction::Deny),
            PolicyRule {
                tool: "Read".into(),
                pattern: None,
                action: PolicyAction::Ask,
                exact: false,
                from_approval: false,
                added_ms: None,
            },
        ],
        unsandboxed: true,
        ..Policy::default()
    };
    let read = |file: &str| crate::fakes::tool("Read", json!({"file_path": file})).call;
    let decided = |policy: &Policy, file: &str| {
        crate::policy::decide(policy, "Read", &read(file), Path::new(WORK), None).map(|(a, _)| a)
    };
    // The person's ask for every read wins over the folder.
    assert_eq!(
        decided(&policy, &format!("{DOCS}/a.md")),
        Some(PolicyAction::Ask)
    );
    policy.rules.pop();
    let edit = crate::fakes::tool(
        "Edit",
        json!({"file_path": format!("{DOCS}/a.md"), "old_string": "a", "new_string": "b"}),
    )
    .call;
    let across = crate::policy::decide_across(
        (&policy, Path::new(WORK)),
        &[(Policy::default(), "/Users/me/Projects/lib".into())],
        "Edit",
        &edit,
        None,
    );
    assert_eq!(across.map(|(a, _)| a), Some(PolicyAction::Deny));
    let across_read = crate::policy::decide_across(
        (&policy, Path::new(WORK)),
        &[],
        "Read",
        &read(&format!("{DOCS}/a.md")),
        None,
    );
    assert_eq!(across_read.map(|(a, _)| a), Some(PolicyAction::Auto));
    policy.unsandboxed = false;
    assert_eq!(decided(&policy, &format!("{DOCS}/a.md")), None);
}

#[test]
fn a_sandbox_shows_the_folders_agents_may_read_and_nothing_else() {
    let policy = Policy {
        rules: vec![
            rule(READ_FOLDER, DOCS, PolicyAction::Auto),
            rule(WRITE_FOLDER, DOCS, PolicyAction::Auto),
            rule(WRITE_FOLDER, "/Users/me/Projects/notes", PolicyAction::Auto),
            rule(WRITE_FOLDER, "/Users/me/Projects/old", PolicyAction::Deny),
            rule(READ_FOLDER, "/run/user/1000", PolicyAction::Auto),
        ],
        ..Policy::default()
    };
    assert_eq!(
        readable(&policy),
        vec![
            std::path::PathBuf::from(DOCS),
            "/Users/me/Projects/notes".into()
        ]
    );
}

#[test]
fn always_allow_offers_the_folder_a_read_outside_names() {
    let offer = |tool: &str, input: serde_json::Value| {
        let call = crate::fakes::tool(tool, input).call;
        offered(&call, Path::new(WORK)).and_then(|r| r.pattern)
    };
    let docs = format!("{DOCS}/docs");
    assert_eq!(
        offer("Glob", json!({"pattern": "**/*.md", "path": docs})),
        Some(docs.clone())
    );
    assert_eq!(
        offer("Read", json!({"file_path": format!("{DOCS}/docs/a.md")})),
        Some(docs.clone())
    );
    // A search names its own folder, a dot in its name or not.
    let dotted = "/Users/me/Projects/example.com".to_owned();
    assert_eq!(
        offer("Grep", json!({"pattern": "x", "path": dotted})),
        Some(dotted)
    );
    // Inside the project, or too broad: nothing.
    assert_eq!(
        offer("Read", json!({"file_path": format!("{WORK}/a.md")})),
        None
    );
    assert_eq!(offer("Read", json!({"file_path": "/Users/me/a.md"})), None);
    assert_eq!(
        offer("Read", json!({"file_path": "/Users/me/.ssh/id_rsa"})),
        None
    );
    // A folder that holds the project, one the rule would not cover the
    // call in, the system's own, or a search from the top: nothing.
    for (tool, input) in [
        ("Read", json!({"file_path": "/Users/me/Projects/notes.md"})),
        (
            "Read",
            json!({"file_path": format!("{DOCS}/docs/CLAUDE.md")}),
        ),
        ("Read", json!({"file_path": format!("{DOCS}/.cfg/a.md")})),
        ("Read", json!({"file_path": "/run/user/1000/bus"})),
        ("Glob", json!({"pattern": "**/*", "path": "/"})),
        ("Glob", json!({"pattern": "/**/*.md"})),
        ("Grep", json!({"pattern": "x", "path": "/Users/me"})),
    ] {
        assert_eq!(offer(tool, input.clone()), None, "{tool} {input}");
    }
}

#[test]
fn a_read_only_project_refuses_every_change_and_still_reads() {
    // Even where the person let agents write to the folder around it.
    let wide = Policy {
        rules: vec![rule(WRITE_FOLDER, "/Users/me/Projects", PolicyAction::Auto)],
        ..Policy::default()
    };
    let policy = with_read_only(wide, &[DOCS.to_owned()]);
    let path = format!("{DOCS}/src/a.rs");
    for (tool, counts) in [("Write", true), ("Edit", false)] {
        let input =
            json!({"file_path": path, "content": "x", "old_string": "a", "new_string": "b"});
        assert!(
            judge(&policy, tool, input, counts).starts_with("Deny"),
            "{tool}"
        );
    }
    assert!(judge(&policy, "Read", json!({"file_path": path}), true).starts_with("Auto"));
    let next = format!("{WORK}/a.rs");
    assert!(
        judge(
            &policy,
            "Write",
            json!({"file_path": next, "content": "x"}),
            true
        )
        .starts_with("ask")
            || judge(
                &policy,
                "Write",
                json!({"file_path": next, "content": "x"}),
                true
            )
            .starts_with("Auto")
    );
}
