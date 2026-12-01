//! Full access (ADR 0019, AC5): every call runs unasked except the
//! "Always asks" list, which holds at every level: keys and passwords, a
//! push (Ovra's own push asks for anything beyond the task's branch), and
//! Ovra's rules and the agents' own settings. The person's deny and ask
//! rules decide first ([`super::decide`]), so a stricter folder rule holds.

use std::path::Path;

use crate::protocol::agents::{ToolCall, ToolKind};

/// The rule name full access decides by, in the activity log.
pub(crate) const FULL_ACCESS_RULE: &str = "full access";

/// Whether full access runs `call` of `tool`, in a session working in
/// `work_dir`, without asking.
pub(crate) fn allows(tool: &str, call: &ToolCall, work_dir: &Path) -> bool {
    // Ovra's own push and key tools keep their own questions.
    if tool == super::PUSH_TOOL || tool == super::keys::KEY_TOOL {
        return false;
    }
    let paths_ok = call
        .paths
        .iter()
        .all(|p| !always_asks_path(work_dir, p, call.kind));
    match call.kind {
        ToolKind::Execute => call
            .command
            .as_deref()
            .is_some_and(|c| paths_ok && !always_asks_command(work_dir, c)),
        ToolKind::Other => false,
        _ => paths_ok,
    }
}

/// A key or password file, an agent's own settings anywhere, or (for a
/// change) one of Ovra's or an agent's protected files in the folder.
fn always_asks_path(work_dir: &Path, path: &str, kind: ToolKind) -> bool {
    let unix = path.replace('\\', "/");
    let inside = super::inside(work_dir, Path::new(path));
    let named = inside.clone().unwrap_or_else(|| unix.clone());
    let changes = matches!(kind, ToolKind::Edit | ToolKind::Delete | ToolKind::Move);
    crate::context::may_name_secret(&named)
        || agent_state(&unix)
        || (changes
            && inside
                .as_deref()
                .is_some_and(|p| crate::protected::changes(p, None)))
}

/// Whether `path` names an agent's own state folder or file anywhere.
fn agent_state(path: &str) -> bool {
    path.split('/').any(|seg| {
        let seg = seg.to_ascii_lowercase();
        crate::protected::AGENT_STATE_IN_HOME
            .iter()
            .any(|state| seg.starts_with(state))
    })
}

/// A command that names a secret, an agent's settings or one of Ovra's
/// rules files, or pushes: those still ask.
fn always_asks_command(work_dir: &Path, command: &str) -> bool {
    if super::offer::refused(command) == Some(crate::protocol::permissions::AlwaysRefused::Secret) {
        return true;
    }
    let words: Vec<String> = command
        .split(|c: char| {
            c.is_whitespace() || matches!(c, ';' | '&' | '|' | '<' | '>' | '(' | ')' | '`' | '=')
        })
        .filter(|w| !w.is_empty())
        .map(|w| {
            w.chars()
                .filter(|c| !matches!(c, '"' | '\'' | '\\'))
                .collect()
        })
        .collect();
    // Any git push: Ovra's own push asks beyond the task's branch.
    let git = words
        .iter()
        .any(|w| super::program(w).iter().any(|n| n == "git"));
    let pushes = git && words.iter().any(|w| w == "push");
    pushes
        || words.iter().any(|w| {
            let bare = w.strip_prefix("./").unwrap_or(w);
            let inside = super::inside(work_dir, Path::new(bare));
            crate::context::may_name_secret(inside.as_deref().unwrap_or(bare))
                || agent_state(bare)
                || inside.is_some_and(|p| !p.is_empty() && crate::protected::changes(&p, None))
        })
}

#[cfg(test)]
mod tests;
