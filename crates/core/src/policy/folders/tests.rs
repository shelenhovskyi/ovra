use std::path::Path;

use serde_json::json;

use super::{READ_FOLDER, WRITE_FOLDER, decide, offered, refused};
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
    for folder in [DOCS, "/srv/data/docs"] {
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
    ] {
        assert!(
            refused(&rule(READ_FOLDER, folder, PolicyAction::Auto)).is_some(),
            "{folder}"
        );
    }
    assert!(refused(&rule(READ_FOLDER, DOCS, PolicyAction::Deny)).is_some());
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
    assert_eq!(
        offer(
            "Grep",
            json!({"pattern": "x", "path": format!("{DOCS}/contracts/decisions.md")})
        ),
        Some(format!("{DOCS}/contracts"))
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
}
