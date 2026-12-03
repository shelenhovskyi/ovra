//! The person's own Claude conversations in a folder, as `claude` keeps
//! them in the account's folder (`projects/<folder key>/<id>.jsonl`), and
//! the command that continues one in a terminal
//! (`docs/specs/terminal-sessions.md`). Only the start of each file is
//! read, for its id, name and first message; nothing of the login
//! (ADR 0006).

use std::ffi::OsString;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use ovra_core::protocol::agents::TerminalConversation;

use crate::claude_lists::CLAUDE_LISTS;

/// How much of each file is read for its name.
const HEAD_BYTES: u64 = 64 * 1024;
/// The longest name kept, in characters, with its `…` if cut.
const TITLE_CHARS: usize = 80;

/// The account's folder: `config_dir`, else the default one's
/// (`CLAUDE_CONFIG_DIR` as the person set it, else `~/.claude`).
pub(crate) fn account_dir(config_dir: Option<PathBuf>) -> Option<PathBuf> {
    config_dir
        .or_else(|| std::env::var_os(CLAUDE_LISTS.config_var).map(PathBuf::from))
        .or_else(|| {
            let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
            Some(PathBuf::from(home).join(CLAUDE_LISTS.home_dir))
        })
}

/// The conversations kept for `cwd` in `account`, newest first, at most
/// `limit`; ones started through `claude -p` or an SDK (Ovra's own among
/// them) and ones with no message of the person's are left out.
pub(crate) fn list(account: &Path, cwd: &Path, limit: usize) -> Vec<TerminalConversation> {
    let dir = account.join(CLAUDE_LISTS.projects).join(folder_key(cwd));
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut files: Vec<(u64, String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let id = path
                .file_name()?
                .to_str()?
                .strip_suffix(".jsonl")
                .filter(|id| is_id(id))?
                .to_owned();
            // Not a link, which could lead anywhere.
            let meta = std::fs::symlink_metadata(&path).ok()?;
            let modified = meta.is_file().then(|| meta.modified().ok())??;
            let ms = modified.duration_since(UNIX_EPOCH).ok()?.as_millis();
            Some((u64::try_from(ms).unwrap_or(u64::MAX), id, path))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    files
        .into_iter()
        .filter_map(|(active_ms, id, path)| {
            let title = title(File::open(path).ok()?, cwd)?;
            Some(TerminalConversation {
                id,
                title,
                active_ms,
            })
        })
        .take(limit)
        .collect()
}

/// An id `claude` gives a conversation: letters, digits and dashes, not
/// starting with a dash, so it can never read as an option.
pub(crate) fn is_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && !id.starts_with('-')
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// The name of `cwd`'s folder among the account's projects: every
/// character but ASCII letters and digits becomes a dash.
fn folder_key(cwd: &Path) -> String {
    cwd.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// The conversation's name: one the person gave it, else the agent's
/// summary, else the start of the person's first message. `None` for a
/// conversation of another folder with the same key, one started without
/// a terminal, or one without a message of the person's.
fn title(file: impl Read, cwd: &Path) -> Option<String> {
    let mut named = None;
    let mut summary = None;
    let mut first = None;
    for line in BufReader::new(file.take(HEAD_BYTES)).lines() {
        let Ok(line) = line else { break };
        let Ok(entry) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        let text = |key: &str| entry.get(key).and_then(|v| v.as_str());
        if text("cwd").is_some_and(|c| Path::new(c) != cwd) {
            return None;
        }
        if text("entrypoint").is_some_and(|e| e.starts_with("sdk")) {
            return None;
        }
        match text("type") {
            Some("custom-title") => named = named.or(text("customTitle").map(str::to_owned)),
            Some("summary") => summary = summary.or(text("summary").map(str::to_owned)),
            Some("user") if first.is_none() => first = said(&entry),
            _ => {}
        }
    }
    first.as_ref()?;
    let title = named.or(summary).or(first)?;
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    Some(match title.char_indices().nth(TITLE_CHARS - 1) {
        Some((at, _)) => format!("{}…", title[..at].trim_end()),
        None => title,
    })
}

/// What the person wrote in a `user` entry: not a tool result, a note of
/// the CLI's own (`isMeta`, `<command-…>` and other marked text) or a
/// subagent's.
fn said(entry: &serde_json::Value) -> Option<String> {
    let flag = |key: &str| entry.get(key).and_then(|v| v.as_bool()) == Some(true);
    if flag("isMeta") || flag("isSidechain") {
        return None;
    }
    let content = entry.get("message")?.get("content")?;
    let text = match content {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Array(parts) => parts
            .iter()
            .filter(|p| p.get("type").and_then(|t| t.as_str()) == Some("text"))
            .filter_map(|p| p.get("text")?.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        _ => return None,
    };
    let text = text.trim();
    (!text.is_empty() && !text.starts_with('<')).then(|| text.to_owned())
}

/// The arguments that continue conversation `id` in a terminal; unless the
/// project is trusted there, its own settings and its `.mcp.json` servers
/// (which the trust fingerprint leaves out) stay out, as in Ovra's sessions.
pub(crate) fn resume_args(id: &str, trusted: bool) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["--resume".into(), id.into()];
    if !trusted {
        args.extend([
            "--setting-sources".into(),
            "user".into(),
            "--strict-mcp-config".into(),
        ]);
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, id: &str, lines: &[serde_json::Value]) -> PathBuf {
        let path = dir.join(format!("{id}.jsonl"));
        let text: Vec<String> = lines.iter().map(ToString::to_string).collect();
        std::fs::write(&path, text.join("\n")).expect("test setup");
        // One time for all, so the order never hangs on the clock's
        // resolution: same-time files come by name.
        File::options()
            .write(true)
            .open(&path)
            .and_then(|f| f.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(2_000_000)))
            .expect("test setup");
        path
    }

    fn user(cwd: &str, text: &str) -> serde_json::Value {
        serde_json::json!({"type": "user", "cwd": cwd, "entrypoint": "cli",
            "message": {"role": "user", "content": text}})
    }

    #[test]
    fn lists_the_persons_conversations_of_this_folder_newest_first() {
        let account = tempfile::tempdir().expect("test setup");
        let cwd = Path::new("/work/my app");
        let dir = account.path().join("projects").join("-work-my-app");
        std::fs::create_dir_all(&dir).expect("test setup");
        let c = "/work/my app";
        let old = write(
            &dir,
            "a1",
            &[
                serde_json::json!({"type": "summary", "summary": "Build fix"}),
                user(c, "fix   the\nbuild"),
            ],
        );
        let set_old = File::options().write(true).open(&old).expect("test setup");
        set_old
            .set_modified(UNIX_EPOCH + std::time::Duration::from_secs(1_000))
            .expect("test setup");
        write(
            &dir,
            "b2",
            &[
                serde_json::json!({"type": "user", "isMeta": true, "message": {"content": "Caveat"}}),
                user(c, "<command-name>/clear</command-name>"),
                serde_json::json!({"type": "user", "cwd": c, "message": {"content": [
                {"type": "text", "text": "Add a dark theme"}]}}),
            ],
        );
        write(
            &dir,
            "c3",
            &[
                serde_json::json!({"type": "custom-title", "customTitle": "Mine"}),
                user(c, "x"),
            ],
        );
        // Ovra's own (`claude -p`), another folder with the same key, no
        // message of the person's, a name that is no id.
        write(
            &dir,
            "d4",
            &[serde_json::json!({"type": "user", "cwd": c,
            "entrypoint": "sdk-cli", "message": {"content": "task"}})],
        );
        write(&dir, "e5", &[user("/work/my-app", "other folder")]);
        write(
            &dir,
            "f6",
            &[serde_json::json!({"type": "summary", "summary": "Only"})],
        );
        write(&dir, "-g7", &[user(c, "dash")]);
        let found = list(account.path(), cwd, 10);
        let ids: Vec<_> = found
            .iter()
            .map(|c| (c.id.as_str(), c.title.as_str()))
            .collect();
        assert_eq!(&ids[..2], [("b2", "Add a dark theme"), ("c3", "Mine")]);
        assert_eq!(ids[2], ("a1", "Build fix"));
        assert_eq!(found[2].active_ms, 1_000_000);
        assert_eq!(list(account.path(), cwd, 1).len(), 1);
        assert!(list(account.path(), Path::new("/elsewhere"), 10).is_empty());
    }

    #[test]
    fn a_long_first_message_is_cut_at_80_characters() {
        let long = "word ".repeat(40);
        let title =
            title(user("/w", &long).to_string().as_bytes(), Path::new("/w")).expect("test setup");
        assert_eq!(title.chars().count(), 80);
        assert!(title.ends_with('…'));
    }

    #[test]
    fn ids_never_read_as_options() {
        assert!(is_id("0c1e2f3a-aaaa-4bbb-8ccc-123456789abc"));
        for id in ["", "-r", "--help", "a b", "a/b", "a;b"] {
            assert!(!is_id(id), "{id}");
        }
        assert_eq!(
            resume_args("abc", false),
            [
                "--resume",
                "abc",
                "--setting-sources",
                "user",
                "--strict-mcp-config"
            ]
        );
        assert_eq!(resume_args("abc", true), ["--resume", "abc"]);
    }
}
