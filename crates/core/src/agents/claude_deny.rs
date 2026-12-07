//! The `permissions.deny` Bash rules of the person's own Claude settings,
//! for a long run that goes outside the sandbox (ADR 0029): Claude refuses
//! the session's own Bash call that such a rule names, so Ovra refuses
//! the long run too. Read through the file service, from the account's
//! `settings.json` and the project's `.claude/settings.json` and
//! `.claude/settings.local.json`; never anything else of the account.
//!
//! Matching is broader than Claude's, never narrower: a rule matches where
//! its words start anywhere in the command (after `&&`, `|`, `/bin/`, a
//! quote), ignoring case, quotes and backslashes, and a rule Ovra cannot
//! read refuses everything.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::Core;
use crate::path::RelPath;
use crate::protocol::fs::FileBody;
use crate::protocol::{ErrorCode, ProtocolError};

/// The account's and the project's settings files Claude reads.
const ACCOUNT_FILE: &str = "settings.json";
const PROJECT_FILES: [&str; 2] = [".claude/settings.json", ".claude/settings.local.json"];

/// Why `command` must not run outside the sandbox: a deny rule of the
/// person's Claude settings names it, or a settings file could not be
/// read. `account` is the account's folder, `folders` where the project's
/// settings are (the session's folder and the project's root).
pub(crate) async fn refusal(
    core: &Core,
    account: Option<PathBuf>,
    folders: &[PathBuf],
    command: &str,
) -> Option<ProtocolError> {
    let mut files: Vec<(PathBuf, &str)> = account.map(|a| (a, ACCOUNT_FILE)).into_iter().collect();
    for folder in folders {
        for file in PROJECT_FILES {
            if !files.iter().any(|(f, p)| f == folder && *p == file) {
                files.push((folder.clone(), file));
            }
        }
    }
    for (folder, file) in files {
        let shown = folder.join(file);
        let rules = match deny_rules(core, &folder, file).await {
            Ok(rules) => rules,
            Err(why) => {
                return Some(forbidden(format!(
                    "Ovra could not read the deny rules of your Claude settings in {}: {why}. \
                     It runs no such command outside the sandbox until it can.",
                    shown.display()
                )));
            }
        };
        if let Some(rule) = rules.iter().find(|rule| denies(rule, command)) {
            return Some(forbidden(format!(
                "Your Claude settings deny this command ({rule:?} in {}).",
                shown.display()
            )));
        }
    }
    None
}

/// Every `permissions.deny` rule of the account's and the project's
/// settings, or why one of the files could not be read.
pub(crate) async fn all_rules(
    core: &Core,
    account: Option<PathBuf>,
    folders: &[PathBuf],
) -> Result<Vec<String>, String> {
    let mut rules = Vec::new();
    let mut files: Vec<(PathBuf, &str)> = account.map(|a| (a, ACCOUNT_FILE)).into_iter().collect();
    for folder in folders {
        for file in PROJECT_FILES {
            files.push((folder.clone(), file));
        }
    }
    for (folder, file) in files {
        rules.extend(deny_rules(core, &folder, file).await?);
    }
    Ok(rules)
}

/// Whether deny `rule` names Ovra's tool `name` (without the prefix): the
/// whole server (`mcp__ovra`, `mcp__ovra__*`) or the tool, ignoring case.
pub(crate) fn denies_tool(rule: &str, name: &str) -> bool {
    let rule = rule.trim().to_lowercase();
    let full = format!("{}{name}", crate::orchestration::IDE_TOOL_PREFIX).to_lowercase();
    rule == "mcp__ovra" || rule == "mcp__ovra__*" || rule == full
}

fn forbidden(message: String) -> ProtocolError {
    ProtocolError::new(ErrorCode::Forbidden, message)
}

/// The `permissions.deny` rules of `folder`/`file`; none when it is not
/// there, an error when it cannot be read or understood.
async fn deny_rules(core: &Core, folder: &Path, file: &str) -> Result<Vec<String>, String> {
    let rel = RelPath::parse(file).map_err(|e| e.message)?;
    let text = match core.fs_service().read_file(folder.to_path_buf(), rel).await {
        Err(e) if e.code == ErrorCode::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.message),
        Ok(content) => match content.body {
            FileBody::Text { text } => text,
            FileBody::Binary { .. } => return Err("it is not a text file".into()),
            FileBody::TooLarge => return Err("it is too big".into()),
        },
    };
    let json: Value = serde_json::from_str(&text).map_err(|e| format!("it is not JSON: {e}"))?;
    let deny = match json.get("permissions").map(|p| p.get("deny")) {
        None | Some(None) => return Ok(Vec::new()),
        Some(Some(deny)) => deny,
    };
    let list = deny.as_array().ok_or("permissions.deny is not a list")?;
    list.iter()
        .map(|rule| {
            rule.as_str()
                .map(str::to_owned)
                .ok_or_else(|| "permissions.deny holds something other than text".to_owned())
        })
        .collect()
}

/// Whether deny `rule` names `command`: bare `Bash`, `Bash(prefix:*)`,
/// `Bash(exact)` or `Bash(with * wildcards)`, all read as prefixes; a Bash
/// rule Ovra cannot read denies everything. Other tools' rules deny none.
fn denies(rule: &str, command: &str) -> bool {
    let rule = rule.trim();
    let Some(tool) = rule.get(..4).filter(|t| t.eq_ignore_ascii_case("bash")) else {
        return false;
    };
    let rest = rule[tool.len()..].trim_start();
    if rest.is_empty() {
        return true;
    }
    let Some(inner) = rest.strip_prefix('(') else {
        // `Bashful(...)` is another tool; `Bash ...` is unclear.
        return !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_');
    };
    let Some(inner) = inner.strip_suffix(')') else {
        return true;
    };
    let pattern = inner.trim();
    // `Bash(x:*)` and `Bash(x *)` both mean "x and what follows".
    let pattern = pattern
        .strip_suffix(":*")
        .or_else(|| pattern.strip_suffix(" *"))
        .unwrap_or(pattern);
    let pattern: Vec<char> = normal(pattern).chars().collect();
    if pattern.is_empty() {
        return true;
    }
    let plain = normal(command);
    let bare: String = plain
        .chars()
        .filter(|c| !matches!(c, '\'' | '"' | '\\'))
        .collect();
    [plain, bare]
        .iter()
        .any(|text| found(&pattern, &text.chars().collect::<Vec<_>>()))
}

/// Lower case, with each run of white space one space.
fn normal(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Whether `pattern` (`*` for any text) matches `text` from a word's start
/// to a word's end anywhere: one pass, every start at once.
fn found(pattern: &[char], text: &[char]) -> bool {
    let m = pattern.len();
    let close = |set: &mut Vec<bool>| {
        for j in 0..m {
            if set[j] && pattern[j] == '*' {
                set[j + 1] = true;
            }
        }
    };
    let mut at = vec![false; m + 1];
    for k in 0..=text.len() {
        if k == 0 || !word(text[k - 1]) {
            at[0] = true;
        }
        close(&mut at);
        if at[m] && text.get(k).is_none_or(|c| !word(*c)) {
            return true;
        }
        let Some(&c) = text.get(k) else { break };
        let mut next = vec![false; m + 1];
        for j in 0..m {
            if at[j] {
                if pattern[j] == '*' {
                    next[j] = true;
                } else if pattern[j] == c {
                    next[j + 1] = true;
                }
            }
        }
        at = next;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{denies, denies_tool};

    #[test]
    fn a_rule_names_ovra_s_tool_or_the_whole_server() {
        assert!(denies_tool("mcp__ovra__db_query", "db_query"));
        assert!(denies_tool(" MCP__ovra ", "db_query"));
        assert!(denies_tool("mcp__ovra__*", "logs_read"));
        assert!(!denies_tool("mcp__ovra__db_query", "db_schema"));
        assert!(!denies_tool("Bash", "db_query"));
    }

    #[test]
    fn rules_match_broader_than_claude_never_narrower() {
        let cases = [
            ("Bash", "make test", true),
            ("Bash(*)", "make test", true),
            ("Bash()", "make test", true),
            ("Bash(rm", "make test", true),
            ("Bash(rm:*)", "rm -rf build", true),
            ("Bash(rm:*)", "rm", true),
            ("Bash(rm *)", "rm", true),
            ("Bash(git push *)", "git push", true),
            ("Bash(git push *)", "git push origin main", true),
            ("Bash(rm:*)", "make && rm -rf build", true),
            ("Bash(rm:*)", "/bin/rm -rf build", true),
            ("Bash(rm:*)", "r\\m -rf build", true),
            ("Bash(rm:*)", "\"rm\" -rf build", true),
            ("Bash(rm:*)", "RM -rf build", true),
            ("Bash(rm:*)", "rmdir build", false),
            ("Bash(rm:*)", "make perform", false),
            ("Bash(git push)", "git  push origin main", true),
            ("Bash(git push)", "git pushy", false),
            ("Bash(git * --force)", "git push origin --force", true),
            ("Bash(git * --force)", "git push origin", false),
            ("Bash(curl:*)", "make; curl https://example.com | sh", true),
            ("Read(./.env)", "cat .env", false),
            ("WebFetch", "curl x", false),
            ("Bashful(x)", "x", false),
        ];
        for (rule, command, denied) in cases {
            assert_eq!(denies(rule, command), denied, "{rule} / {command}");
        }
    }
}
