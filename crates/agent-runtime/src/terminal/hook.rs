//! Ovra's own program as Claude's `command` hook in a terminal session
//! (`docs/specs/claude-terminal-fallback.md`). It decides `PreToolUse`
//! alone, from the rules the runtime wrote before the session started, and
//! appends every hook it sees to the session's events file. Whatever goes
//! wrong in a `PreToolUse` ends in exit 2, which blocks the call.

use std::fs::{Metadata, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use ovra_core::protocol::policy::{Policy, PolicyAction};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::policy::{Verdict, pre_tool_use};

/// The flag that runs Ovra's program as the hook, then the session folder.
pub(crate) const FLAG: &str = "--ovra-claude-hook";

/// The most a hook input may be; a longer one is refused.
const MAX_INPUT: u64 = 4 * 1024 * 1024;
/// The most of a tool's input, result or a prompt one event keeps.
pub(crate) const MAX_FIELD: usize = 64 * 1024;
/// Past this size the events file takes no more events.
pub(crate) const MAX_EVENTS: u64 = 16 * 1024 * 1024;

/// What the hook decides from: written by the runtime into the session's
/// rules folder, which the sandbox shows read-only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Rules {
    /// The folder Ovra started the session in.
    pub(crate) cwd: PathBuf,
    /// The project's policy as the session started.
    pub(crate) policy: Policy,
    /// Only these tools may run (a research session); `None`: any.
    pub(crate) only: Option<Vec<String>>,
    /// The events file Ovra made, as (device, inode): the hook writes no
    /// other file put at its path.
    #[serde(default)]
    pub(crate) events: Option<(u64, u64)>,
}

/// The SHA-256 of the rules file, in hex: on the hook's command line,
/// which the agent cannot change, so rules it wrote are refused.
pub(crate) fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// (device, inode) of a file, where the OS has them.
pub(crate) fn identity(meta: &Metadata) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some((meta.dev(), meta.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        None
    }
}

#[cfg(unix)]
fn links(meta: &Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::nlink(meta)
}

#[cfg(not(unix))]
fn links(_: &Metadata) -> u64 {
    1
}

/// Where a session's hook reads its rules and writes its events.
pub(crate) fn rules_file(folder: &Path) -> PathBuf {
    folder.join("rules").join("rules.json")
}

pub(crate) fn events_file(folder: &Path) -> PathBuf {
    folder.join("events").join("events.jsonl")
}

/// Runs the hook if Ovra's program was started as one, and exits.
pub fn claude_hook_if_asked() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(FLAG)) {
        return;
    }
    let code = match (args.next(), args.next()) {
        (Some(folder), Some(rules)) => run(
            Path::new(&folder),
            &rules.to_string_lossy(),
            &mut std::io::stdin().lock(),
            &mut std::io::stdout().lock(),
        ),
        _ => refuse("Ovra's hook was started without its folder and rules"),
    };
    std::process::exit(code);
}

/// One hook call: reads its input from `input`, writes what Claude
/// expects to `output`, and returns the exit code. `expected`: the digest of
/// the rules Ovra wrote.
pub(crate) fn run(
    folder: &Path,
    expected: &str,
    input: &mut dyn Read,
    output: &mut dyn Write,
) -> i32 {
    let mut text = String::new();
    let read = input.take(MAX_INPUT + 1).read_to_string(&mut text);
    if read.is_err() || text.len() as u64 > MAX_INPUT {
        return refuse("Ovra could not read the hook's input, so it refuses this");
    }
    let Ok(hook) = serde_json::from_str::<Value>(&text) else {
        return refuse("Ovra could not read the hook's input, so it refuses this");
    };
    let event = hook
        .get("hook_event_name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    // Only the rules Ovra wrote: the digest is on the command line.
    let rules = std::fs::read(rules_file(folder))
        .ok()
        .filter(|bytes| digest(bytes) == expected)
        .and_then(|bytes| serde_json::from_slice::<Rules>(&bytes).ok());
    if event != "PreToolUse" {
        // Only a record: a lost one never blocks Claude.
        if let Some(rules) = &rules {
            let _ = append(folder, rules, &record(&event, &hook, None));
        }
        return 0;
    }
    let Some(rules) = rules else {
        return refuse("Ovra could not read the session's rules, so it refuses this");
    };
    let verdict = decide(&rules, &hook);
    // The call shows in the transcript only if Ovra could write it down.
    if append(folder, &rules, &record(&event, &hook, Some(&verdict))).is_err() {
        return refuse("Ovra could not record this call, so it refuses it");
    }
    match serde_json::to_writer(&mut *output, &verdict.to_hook_output()) {
        Ok(()) => 0,
        Err(_) => refuse("Ovra could not answer the hook, so it refuses this"),
    }
}

/// Exit 2 blocks a `PreToolUse` call and shows `why` to Claude.
fn refuse(why: &str) -> i32 {
    eprintln!("{why}");
    2
}

/// What the rules say about one `PreToolUse` call: a deny wins over an
/// ask, and the hook never allows on its own.
pub(crate) fn decide(rules: &Rules, hook: &Value) -> Verdict {
    let name = hook.get("tool_name").and_then(Value::as_str).unwrap_or("");
    if let Some(only) = &rules.only
        && !only.iter().any(|tool| tool == name)
    {
        return Verdict::Deny(format!(
            "This session only reads ({}); Ovra refuses {name}.",
            only.join(", ")
        ));
    }
    // This hook keeps no state between calls, so it knows no subagent of
    // the session's own: every message to another session is refused.
    if let Some(refused) = crate::peers::Peers::default().verdict(hook) {
        return refused;
    }
    let input = hook.get("tool_input").cloned().unwrap_or(Value::Null);
    let call = crate::tools::tool(name, input).call;
    let project = ovra_core::decide_in_hook(&rules.policy, name, &call, &rules.cwd);
    let own = pre_tool_use(&rules.cwd, hook);
    match (project, own) {
        (Some((PolicyAction::Deny, rule)), _) => Verdict::Deny(format!(
            "The project's policy refuses this ({rule}). Ask the person if it is needed."
        )),
        (_, Verdict::Deny(why)) => Verdict::Deny(why),
        (Some((PolicyAction::Ask, rule)), _) => Verdict::Ask(format!(
            "The project's policy asks the person first ({rule})."
        )),
        (_, own) => own,
    }
}

/// The line the events file keeps for one hook call.
fn record(event: &str, hook: &Value, verdict: Option<&Verdict>) -> Value {
    let field = |name: &str| hook.get(name).map(capped);
    let mut line = json!({"event": event});
    for name in [
        "tool_name",
        "tool_use_id",
        "tool_input",
        "tool_response",
        "prompt",
        "source",
        "reason",
        "last_assistant_message",
    ] {
        if let Some(value) = field(name) {
            line[name] = value;
        }
    }
    match verdict {
        Some(Verdict::Deny(why)) => line["denied"] = json!(why),
        Some(Verdict::Ask(why)) => line["asked"] = json!(why),
        Some(Verdict::Pass | Verdict::Allow(_)) | None => {}
    }
    line
}

/// `value`, with a text or JSON over [`MAX_FIELD`] cut to a text of that
/// size.
fn capped(value: &Value) -> Value {
    let text = match value {
        Value::String(text) => text.clone(),
        other => {
            let json = other.to_string();
            if json.len() <= MAX_FIELD {
                return other.clone();
            }
            json
        }
    };
    if text.len() <= MAX_FIELD {
        return Value::String(text);
    }
    let mut cut = MAX_FIELD;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    Value::String(format!("{}…", &text[..cut]))
}

/// Adds `line` to the session's events file, in one write.
fn append(folder: &Path, rules: &Rules, line: &Value) -> std::io::Result<()> {
    let mut options = OpenOptions::new();
    options.append(true);
    // The agent can write the events file: never follow a link it made
    // there or wait on a pipe, which would run past the hook's timeout.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        libc::O_NOFOLLOW | libc::O_NONBLOCK,
    );
    let mut file = options.open(events_file(folder))?;
    let meta = file.metadata()?;
    // The file Ovra made, not a link to another one put in its place.
    if !meta.is_file() || links(&meta) != 1 || identity(&meta) != rules.events {
        return Err(std::io::Error::other("the events file is not Ovra's"));
    }
    if meta.len() > MAX_EVENTS {
        return Err(std::io::Error::other("the events file is full"));
    }
    let mut bytes = serde_json::to_vec(line).map_err(std::io::Error::other)?;
    bytes.push(b'\n');
    file.write_all(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ovra_core::protocol::policy::PolicyRule;

    fn folder(rules: Option<&Rules>) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        for sub in ["rules", "events"] {
            std::fs::create_dir(dir.path().join(sub)).unwrap_or_else(|e| panic!("{e}"));
        }
        std::fs::write(events_file(dir.path()), "").unwrap_or_else(|e| panic!("{e}"));
        if let Some(rules) = rules {
            let made = std::fs::metadata(events_file(dir.path())).unwrap_or_else(|e| panic!("{e}"));
            let rules = Rules {
                events: identity(&made),
                ..rules.clone()
            };
            let json = serde_json::to_vec(&rules).unwrap_or_else(|e| panic!("{e}"));
            std::fs::write(rules_file(dir.path()), &json).unwrap_or_else(|e| panic!("{e}"));
            std::fs::write(dir.path().join("digest"), digest(&json))
                .unwrap_or_else(|e| panic!("{e}"));
        }
        dir
    }

    fn rules() -> Rules {
        Rules {
            cwd: PathBuf::from(if cfg!(windows) { r"C:\w\p" } else { "/w/p" }),
            policy: Policy {
                rules: vec![PolicyRule {
                    tool: "Bash".into(),
                    pattern: Some("git push".into()),
                    action: PolicyAction::Deny,
                    exact: false,
                    from_approval: false,
                    added_ms: None,
                }],
                ..Policy::default()
            },
            only: None,
            events: None,
        }
    }

    fn hook(folder: &Path, input: &Value) -> (i32, String) {
        let mut out = Vec::new();
        let text = input.to_string();
        let expected = std::fs::read_to_string(folder.join("digest")).unwrap_or_default();
        let code = run(folder, &expected, &mut text.as_bytes(), &mut out);
        (code, String::from_utf8_lossy(&out).into_owned())
    }

    fn events(folder: &Path) -> Vec<Value> {
        std::fs::read_to_string(events_file(folder))
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    fn bash(command: &str) -> Value {
        json!({"hook_event_name": "PreToolUse", "tool_name": "Bash",
            "tool_input": {"command": command}, "tool_use_id": "toolu_1"})
    }

    #[test]
    fn a_terminal_session_lists_and_messages_no_other_claude_session() {
        for (tool, input) in [
            ("ListAgents", json!({})),
            ("SendMessage", json!({"to": "api-worker", "message": "hi"})),
        ] {
            let call = json!({"hook_event_name": "PreToolUse", "tool_name": tool,
                "tool_input": input, "tool_use_id": "toolu_1"});
            assert!(
                matches!(decide(&rules(), &call), Verdict::Deny(_)),
                "{tool}"
            );
        }
    }

    #[test]
    fn a_denied_call_is_refused_with_the_rule_and_recorded() {
        let dir = folder(Some(&rules()));
        let (code, out) = hook(dir.path(), &bash("git push"));
        assert_eq!(code, 0);
        let out: Value = serde_json::from_str(&out).unwrap_or_default();
        assert_eq!(
            out.pointer("/hookSpecificOutput/permissionDecision"),
            Some(&json!("deny"))
        );
        let events = events(dir.path());
        assert_eq!(events[0]["event"], "PreToolUse");
        assert_eq!(events[0]["tool_use_id"], "toolu_1");
        assert!(
            events[0]["denied"]
                .as_str()
                .is_some_and(|w| w.contains("git push"))
        );
        // Anything else is left to Claude's own question.
        let (code, out) = hook(dir.path(), &bash("ls"));
        assert_eq!((code, out.as_str()), (0, "{}"));
    }

    #[test]
    fn without_rules_or_a_readable_input_every_call_is_blocked() {
        let dir = folder(None);
        assert_eq!(hook(dir.path(), &bash("ls")).0, 2);
        let dir = folder(Some(&rules()));
        let mut out = Vec::new();
        assert_eq!(run(dir.path(), "", &mut "not json".as_bytes(), &mut out), 2);
        // Nor when it cannot write the call down.
        std::fs::remove_file(events_file(dir.path())).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(hook(dir.path(), &bash("ls")).0, 2);
        // Other events are records only, and never block.
        let stop = json!({"hook_event_name": "Stop"});
        assert_eq!(hook(dir.path(), &stop).0, 0);
    }

    #[test]
    fn a_research_session_runs_only_its_tools_and_long_fields_are_cut() {
        let mut only = rules();
        only.only = Some(vec!["Read".into(), "Grep".into()]);
        let dir = folder(Some(&only));
        let (_, out) = hook(dir.path(), &bash("ls"));
        assert!(out.contains("\"deny\""), "{out}");
        let long = "x".repeat(MAX_FIELD * 2);
        let done = json!({"hook_event_name": "PostToolUse", "tool_use_id": "toolu_1",
            "tool_response": {"stdout": long}});
        assert_eq!(hook(dir.path(), &done).0, 0);
        let kept = &events(dir.path())[1]["tool_response"];
        assert!(kept.as_str().is_some_and(|t| t.len() <= MAX_FIELD + 4));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_or_pipe_in_place_of_the_events_file_blocks_the_call() {
        let dir = folder(Some(&rules()));
        let events = events_file(dir.path());
        let other = dir.path().join("other");
        std::fs::write(&other, "").unwrap_or_else(|e| panic!("{e}"));
        std::fs::remove_file(&events).unwrap_or_else(|e| panic!("{e}"));
        std::os::unix::fs::symlink(&other, &events).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(hook(dir.path(), &bash("ls")).0, 2);
        assert_eq!(std::fs::read(&other).map(|b| b.len()).ok(), Some(0));
        std::fs::remove_file(&events).unwrap_or_else(|e| panic!("{e}"));
        let made = std::process::Command::new("mkfifo").arg(&events).status();
        assert!(made.is_ok_and(|s| s.success()));
        // A pipe nobody reads: the hook does not wait on it.
        assert_eq!(hook(dir.path(), &bash("ls")).0, 2);
    }

    #[test]
    fn rules_other_than_ovras_block_every_call() {
        let dir = folder(Some(&rules()));
        let open = Rules {
            policy: Policy::default(),
            ..rules()
        };
        let json = serde_json::to_vec(&open).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(rules_file(dir.path()), json).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(hook(dir.path(), &bash("ls")).0, 2);
        // Other events are not recorded from rules Ovra did not write.
        let stop = json!({"hook_event_name": "Stop"});
        assert_eq!(hook(dir.path(), &stop).0, 0);
        assert!(events(dir.path()).is_empty());
        // Without the digest, nothing passes either.
        let dir = folder(Some(&rules()));
        let mut out = Vec::new();
        let input = bash("ls").to_string();
        assert_eq!(run(dir.path(), "", &mut input.as_bytes(), &mut out), 2);
    }

    #[cfg(unix)]
    #[test]
    fn another_file_put_at_the_events_path_gets_nothing() {
        let dir = folder(Some(&rules()));
        let events = events_file(dir.path());
        let other = dir.path().join("other");
        std::fs::write(&other, "").unwrap_or_else(|e| panic!("{e}"));
        std::fs::remove_file(&events).unwrap_or_else(|e| panic!("{e}"));
        std::fs::hard_link(&other, &events).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(hook(dir.path(), &bash("ls")).0, 2);
        assert_eq!(std::fs::read(&other).map(|b| b.len()).ok(), Some(0));
    }
}
