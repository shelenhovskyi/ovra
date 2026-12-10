//! The wall between groups of projects (ADR 0038, amendment 2026-12-10):
//! an agent never reads or changes a folder of a project on another side
//! of it. Every tool call of a session passes here before anything else
//! decides it, at every level, Bypass included. Lexical, as the policy's
//! folder rules are: a link or a path a shell builds is the sandbox's to
//! keep, and Claude's own deny rules for the same folders (passed at
//! launch, [`crate::services::AgentSpec::walled`]) hold its file tools
//! whatever path they are given.

use std::path::Path;

use crate::protocol::agents::ToolKind;

use super::ToolRequest;

/// Why `request`, a call made in `cwd`, may not run: it names a path in
/// one of `walled`, or (a command or another server's tool) writes one
/// out in full. Ovra's own tools keep to their project themselves.
pub(crate) fn refusal(walled: &[String], cwd: &Path, request: &ToolRequest) -> Option<String> {
    if walled.is_empty()
        || request
            .name
            .starts_with(crate::orchestration::IDE_TOOL_PREFIX)
    {
        return None;
    }
    let call = &request.call;
    let by_path = call.paths.iter().any(|path| {
        walled
            .iter()
            .any(|root| crate::policy::folders::within(Path::new(root), cwd, path).is_some())
    });
    // A command, or another server's tool, names a folder in its text; a
    // file tool's own content (a doc that names a path) reveals nothing.
    let texts: Vec<String> = match call.kind {
        ToolKind::Execute => call.command.iter().cloned().collect(),
        ToolKind::Other => {
            let mut texts = Vec::new();
            strings(&request.input, &mut texts);
            texts
        }
        _ => Vec::new(),
    };
    let by_text = texts.iter().any(|text| {
        let text = crate::policy::fold(text);
        walled
            .iter()
            .any(|root| names(&text, &crate::policy::fold(root)))
    });
    (by_path || by_text).then(|| REFUSAL.to_owned())
}

/// What the agent hears.
const REFUSAL: &str = "That folder belongs to a project in another group: agents here never \
     read or change it (the wall between groups). Work with what this project has; if the \
     work needs that project, say so in your answer and the person can start a task there.";

/// Every string in `value`, decoded (a Windows path's `\\` as one).
fn strings(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::String(text) => out.push(text.clone()),
        serde_json::Value::Array(items) => items.iter().for_each(|v| strings(v, out)),
        serde_json::Value::Object(map) => map.values().for_each(|v| strings(v, out)),
        _ => {}
    }
}

/// Whether `text` holds the folder `root` written out in full, as itself
/// or the start of a longer path (`/w/api` in `cat /w/api/x`, not in
/// `/w/apis`).
fn names(text: &str, root: &str) -> bool {
    let root = root.trim_end_matches(['/', '\\']);
    if root.is_empty() {
        return false;
    }
    text.match_indices(root).any(|(at, _)| {
        text[at + root.len()..]
            .chars()
            .next()
            .is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '-' | '_' | '.')))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::agents::ToolCall;

    fn request(name: &str, kind: ToolKind, paths: &[&str], command: Option<&str>) -> ToolRequest {
        ToolRequest {
            name: name.into(),
            input: serde_json::json!({ "command": command, "file_path": paths.first() }),
            call: ToolCall {
                kind,
                paths: paths.iter().map(|p| (*p).to_owned()).collect(),
                command: command.map(Into::into),
                url: None,
            },
            written: None,
        }
    }

    #[test]
    fn calls_into_another_group_s_folder_are_refused() {
        let walled = ["/w/tgym".to_owned()];
        let cwd = Path::new("/w/spark/ios");
        let refused = |r: &ToolRequest| refusal(&walled, cwd, r).is_some();
        assert!(refused(&request(
            "Read",
            ToolKind::Read,
            &["/w/tgym/app.rs"],
            None
        )));
        assert!(refused(&request(
            "Grep",
            ToolKind::Search,
            &["../../tgym"],
            None
        )));
        assert!(refused(&request(
            "Edit",
            ToolKind::Edit,
            &["/w/tgym"],
            None
        )));
        assert!(refused(&request(
            "Bash",
            ToolKind::Execute,
            &[],
            Some("cat /w/tgym/.env")
        )));
        assert!(refused(
            &request("mcp__fs__read", ToolKind::Other, &[], None).tap(|r| {
                r.input = serde_json::json!({"path": "/w/tgym/src"});
            })
        ));
        // A file that only names the folder in its text is no read of it.
        let mut write = request("Write", ToolKind::Edit, &["docs/a.md"], None);
        write.input = serde_json::json!({"file_path": "docs/a.md", "content": "see /w/tgym/x"});
        assert!(!refused(&write));
        // Its own folder, a longer name, and Ovra's own tools go on.
        assert!(!refused(&request(
            "Read",
            ToolKind::Read,
            &["src/main.rs"],
            None
        )));
        assert!(!refused(&request(
            "Bash",
            ToolKind::Execute,
            &[],
            Some("ls /w/tgym-old /w/tgym_2")
        )));
        assert!(!refused(
            &request("mcp__ovra__start_task", ToolKind::Other, &[], None)
                .tap(|r| r.input = serde_json::json!({"project": "/w/tgym"}))
        ));
        assert!(
            refusal(
                &[],
                cwd,
                &request("Read", ToolKind::Read, &["/w/tgym/a"], None)
            )
            .is_none()
        );
    }

    trait Tap: Sized {
        fn tap(mut self, f: impl FnOnce(&mut Self)) -> Self {
            f(&mut self);
            self
        }
    }
    impl Tap for ToolRequest {}
}
