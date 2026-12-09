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
    // `Path` drops a `.` inside a path; the rule keeps the text as written.
    if folder
        .split(['/', '\\'])
        .any(|part| part == "." || part == "..")
    {
        return Some("a folder rule's path has no `.` or `..` parts");
    }
    let path = Path::new(folder);
    let mut names = Vec::new();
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
                names.push(plain(&name));
            }
            Component::RootDir | Component::Prefix(_) => {}
            Component::CurDir | Component::ParentDir => {
                return Some("a folder rule's path has no `.` or `..` parts");
            }
        }
    }
    if names
        .iter()
        .any(|name| SETTINGS_FOLDERS.contains(&name.as_str()))
        || names.first().is_some_and(|first| {
            SYSTEM_FOLDERS.contains(&first.as_str())
                || (first == "var" && names.get(1).is_none_or(|second| second != "home"))
        })
    {
        return Some(
            "a folder rule names a folder of your own, not the system's or apps' settings",
        );
    }
    // `/Users/name` is a home folder (`/var/home/name` on some Linux
    // systems); a folder rule names one below it.
    let home_depth = if names.first().is_some_and(|f| f == "var") {
        3
    } else {
        2
    };
    if !path.is_absolute() || names.len() <= home_depth || folder.ends_with(['/', '\\']) {
        return Some("a folder rule names a folder by its full path, below the home folder");
    }
    None
}

/// Top folders of the system, never a person's own: sockets (`/run`, a
/// way out of the sandbox), devices, settings, programs. In lower case.
const SYSTEM_FOLDERS: &[&str] = &[
    "run",
    "proc",
    "sys",
    "dev",
    "tmp",
    "etc",
    "usr",
    "bin",
    "sbin",
    "lib",
    "lib32",
    "lib64",
    "libx32",
    "boot",
    "root",
    "private",
    "system",
    "library",
    "applications",
    "cores",
    "snap",
    "nix",
    "windows",
    "programdata",
    "program files",
    "program files (x86)",
];

/// Folders of apps' settings and logins in a home folder (macOS, Windows),
/// at any depth. In lower case.
const SETTINGS_FOLDERS: &[&str] = &["library", "appdata"];

/// A name as the checks compare it: in lower case, without the trailing
/// dots and spaces Windows drops.
fn plain(name: &str) -> String {
    name.trim_end_matches(['.', ' ']).to_lowercase()
}

/// Whether `rel` (a path inside a named folder, `/` separators) is one a
/// folder rule may cover: no hidden name (logins and settings such as
/// `.ssh`, and every tool's own folder such as `.vscode`), no apps'
/// settings folder, nothing kept out of quiet reads; for a write, also no
/// protected file or file that says what commands run, at any depth, since
/// a folder may hold whole repositories.
fn covered(rel: &str, writes: bool) -> bool {
    let rel = super::fold(rel);
    let names: Vec<String> = rel.split('/').map(plain).collect();
    if names
        .iter()
        .any(|name| name.starts_with('.') || SETTINGS_FOLDERS.contains(&name.as_str()))
        || super::quiet::kept_out(&rel)
    {
        return false;
    }
    if !writes {
        return true;
    }
    if super::short_name(&rel) {
        return false;
    }
    !(0..names.len()).any(|i| {
        let below = names[i..].join("/");
        super::runs_commands(&below)
            || crate::protected::changes(&below, None)
            || super::quiet::kept_out(&below)
    })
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
            within(Path::new(folder), work_dir, p).is_some_and(|rel| covered(&rel, writes))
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

/// `policy` with a `WriteFolder` `deny` for each of `roots`, the folders
/// of projects the person set to read only (ADR 0038): no agent changes
/// them, at any level, Bypass included.
pub(crate) fn with_read_only(mut policy: Policy, roots: &[String]) -> Policy {
    for root in roots {
        policy.rules.push(PolicyRule {
            tool: WRITE_FOLDER.to_owned(),
            pattern: Some(root.clone()),
            action: PolicyAction::Deny,
            exact: false,
            from_approval: false,
            added_ms: None,
        });
    }
    policy
}

/// The folders a sandbox shows read-only for `policy`: each one a folder
/// rule lets agents read (`ReadFolder` or `WriteFolder` `auto`).
pub(crate) fn readable(policy: &Policy) -> Vec<std::path::PathBuf> {
    let mut folders: Vec<std::path::PathBuf> = policy
        .rules
        .iter()
        .filter(|r| {
            r.action == PolicyAction::Auto && (r.tool == READ_FOLDER || r.tool == WRITE_FOLDER)
        })
        .filter(|r| refused(r).is_none())
        .filter_map(|r| r.pattern.as_deref().map(std::path::PathBuf::from))
        .collect();
    folders.dedup();
    folders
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
/// folder before any pattern), when a rule for it can be kept, does not
/// hold the session's folder, and would allow this call.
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
    // A search names its folder; a name with a dot may be one too.
    if call.kind == ToolKind::Read {
        folder.pop();
    }
    // Never a folder that holds the session's own.
    if super::as_written(&folder, &work_dir.join("x")).is_some() {
        return None;
    }
    let rule = PolicyRule {
        tool: READ_FOLDER.to_owned(),
        pattern: Some(folder.to_string_lossy().into_owned()),
        action: PolicyAction::Auto,
        exact: false,
        from_approval: true,
        added_ms: None,
    };
    if refused(&rule).is_some() {
        return None;
    }
    // Only a rule that would allow this very call.
    let alone = Policy {
        rules: vec![rule.clone()],
        ..Policy::default()
    };
    matches!(
        decide(&alone, call, work_dir, true),
        Some((PolicyAction::Auto, _))
    )
    .then_some(rule)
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
