//! Folders outside the project that agents may read, or write
//! (`docs/specs/unsandboxed-rules.md`, "Folders outside the project"):
//! rules of two pseudo-tools whose match is a folder's absolute path.
//!
//! - `ReadFolder(<folder>)` `auto`: reads and searches there run without
//!   asking.
//! - `WriteFolder(<folder>)` `auto`: edits there too; `deny`: never.
//!
//! The three levels Settings shows are made of these: "Read only" is both
//! with `WriteFolder` `deny`, "Read, ask before writing" is `ReadFolder`
//! alone, "Read and write" is both `auto`. Like any `auto` rule they count
//! only where [`super::counts_auto`] says; a `deny` always holds.

use std::path::{Component, Path};

use crate::protocol::agents::{ToolCall, ToolKind};
use crate::protocol::policy::{Policy, PolicyAction, PolicyRule};

pub(crate) const READ_FOLDER: &str = "ReadFolder";
pub(crate) const WRITE_FOLDER: &str = "WriteFolder";

/// Why a folder rule cannot be kept; `None` when it can.
pub(crate) fn refused(rule: &PolicyRule) -> Option<&'static str> {
    let Some(folder) = &rule.pattern else {
        return Some("a folder rule names the folder's full path");
    };
    if rule.exact {
        return Some("a folder rule has no exact match");
    }
    match (rule.tool.as_str(), rule.action) {
        (READ_FOLDER, PolicyAction::Auto)
        | (WRITE_FOLDER, PolicyAction::Auto | PolicyAction::Deny) => {}
        (READ_FOLDER, _) => return Some("reading a folder is allowed or, without a rule, asked"),
        _ => return Some("writing to a folder is allowed or refused"),
    }
    let path = Path::new(folder);
    let mut names = 0;
    for part in path.components() {
        match part {
            Component::Normal(name) => {
                let name = name.to_string_lossy();
                // Hidden folders hold logins and settings (`~/.ssh`,
                // `~/.claude`); globs would name more than one folder.
                if name.starts_with('.') || name.contains(['*', '?', '[', '~', '$', '%']) {
                    return Some(
                        "a folder rule names a plain folder, not a hidden one or a pattern",
                    );
                }
                names += 1;
            }
            Component::RootDir | Component::Prefix(_) => {}
            Component::CurDir | Component::ParentDir => {
                return Some("a folder rule's path has no `.` or `..` parts");
            }
        }
    }
    // `/Users/name` is a home folder; a folder rule names one below it.
    if !path.is_absolute() || names < 3 || folder.ends_with(['/', '\\']) {
        return Some("a folder rule names a folder by its full path, below the home folder");
    }
    None
}

/// What the person's folder rules say about `call` of a session working
/// in `work_dir`: a `deny` always, an `auto` only where `counts` (the
/// session is contained, or the person opted in). The text names the
/// rule, so the links check can find the folder ([`folder_of`]).
pub(crate) fn decide(
    policy: &Policy,
    call: &ToolCall,
    work_dir: &Path,
    counts: bool,
) -> Option<(PolicyAction, String)> {
    if call.paths.is_empty() {
        return None;
    }
    let rules = |tool: &'static str, action: PolicyAction| {
        policy
            .rules
            .iter()
            .filter(move |r| r.tool == tool && r.action == action)
            .filter_map(|r| Some((r, r.pattern.as_deref()?)))
    };
    let all_in = |folder: &str, writes: bool| {
        call.paths.iter().all(|p| {
            within(Path::new(folder), work_dir, p).is_some_and(|rel| {
                let rel = super::fold(&rel);
                !super::quiet::kept_out(&rel)
                    && !(writes
                        && (super::runs_commands(&rel)
                            || super::short_name(&rel)
                            || crate::protected::changes(&rel, None)))
            })
        })
    };
    match call.kind {
        ToolKind::Edit | ToolKind::Delete | ToolKind::Move => {
            let any_in = |folder: &str| {
                call.paths
                    .iter()
                    .any(|p| within(Path::new(folder), work_dir, p).is_some())
            };
            if let Some((rule, _)) =
                rules(WRITE_FOLDER, PolicyAction::Deny).find(|(_, f)| any_in(f))
            {
                return Some((PolicyAction::Deny, super::text(rule)));
            }
            let (rule, _) = rules(WRITE_FOLDER, PolicyAction::Auto)
                .filter(|_| counts)
                .find(|(_, f)| all_in(f, true))?;
            Some((PolicyAction::Auto, super::text(rule)))
        }
        ToolKind::Read | ToolKind::Search if counts => {
            let (rule, _) = rules(READ_FOLDER, PolicyAction::Auto)
                .chain(rules(WRITE_FOLDER, PolicyAction::Auto))
                .find(|(_, f)| all_in(f, false))?;
            Some((PolicyAction::Auto, super::text(rule)))
        }
        _ => None,
    }
}

/// The folder a decision of [`decide`] names, from its text.
pub(crate) fn folder_of(decided: &str) -> Option<&str> {
    [READ_FOLDER, WRITE_FOLDER]
        .iter()
        .find_map(|tool| decided.strip_prefix(tool)?.strip_prefix('('))?
        .strip_suffix(')')
}

/// "Always allow reading <folder>" for a read or search outside the
/// session's folder: the folder it names (a file's own folder, a search's
/// folder before any pattern), when every path of the call is inside it
/// and a rule for it can be kept.
pub(crate) fn offered(call: &ToolCall, work_dir: &Path) -> Option<PolicyRule> {
    if !matches!(call.kind, ToolKind::Read | ToolKind::Search) {
        return None;
    }
    let first = Path::new(call.paths.first()?);
    if !first.is_absolute() || super::inside(work_dir, &first.join("x")).is_some() {
        return None;
    }
    // The folders before any pattern, then a file's own folder.
    let mut folder = std::path::PathBuf::new();
    for part in first.components() {
        if part.as_os_str().to_string_lossy().contains(['*', '?', '[']) {
            break;
        }
        folder.push(part);
    }
    if call.kind == ToolKind::Read || folder.extension().is_some() {
        folder.pop();
    }
    let rule = PolicyRule {
        tool: READ_FOLDER.to_owned(),
        pattern: Some(folder.to_string_lossy().into_owned()),
        action: PolicyAction::Auto,
        exact: false,
        from_approval: true,
    };
    let all_in = call
        .paths
        .iter()
        .all(|p| within(&folder, work_dir, p).is_some());
    (refused(&rule).is_none() && all_in).then_some(rule)
}

/// `path` (relative ones from `work_dir`) relative to `folder` as written,
/// empty for the folder itself, if it stays inside; lexical, the links
/// check follows links.
pub(crate) fn within(folder: &Path, work_dir: &Path, path: &str) -> Option<String> {
    if path.starts_with('~') || path.contains(['$', '%']) {
        return None;
    }
    let full = work_dir.join(path).join("x");
    let below = super::as_written(folder, &full)?;
    Some(below.strip_suffix('x')?.trim_end_matches('/').to_owned())
}

// Unix paths: a Windows run has its own drive letters.
#[cfg(all(test, unix))]
mod tests;
