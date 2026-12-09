//! claude.ai connectors (Docs, Drive, Gmail, ...) and Artifacts for the
//! sessions that run as the person (`docs/specs/claude-ai-reach.md`).
//!
//! `--strict-mcp-config` keeps both out of every session: Claude adds them
//! only without it. So where an agent already runs as the person (outside
//! any sandbox, at Auto or Bypass), the flag goes, and `deniedMcpServers`
//! in `--settings` names every server of the person's own files that Ovra
//! did not pass: those still load only as Ovra decides. Artifacts in `-p`
//! need `CLAUDE_CODE_ARTIFACT=1` (Claude's own switch, not documented: if
//! it is renamed, sessions only lose Artifacts).

use std::ffi::{OsStr, OsString};
use std::path::Path;

use ovra_core::protocol::agents::SessionMode;
use ovra_core::services::AgentSpec;
use serde_json::Value;

/// Claude's switch for its Artifacts server in `-p`.
pub(crate) const ARTIFACT_VAR: &str = "CLAUDE_CODE_ARTIFACT";

const STRICT: &str = "--strict-mcp-config";

/// Claude's name for its Artifacts server in `--tools`: a list without it
/// keeps the server out ("artifact_tool_denied (tools_list)", claude
/// 2.1.339), whatever [`ARTIFACT_VAR`] says.
const ARTIFACT_TOOL: &str = "Artifact";

/// Whether `spec`'s session gets the person's claude.ai connectors and
/// Artifacts, as their own Claude Code session in the folder would: it runs
/// as the person (outside the sandbox, its commands not held in one) and
/// is no research session (which only reads, some of it written by others)
/// or terminal one. A task's lead gets them as it gets the person's own
/// servers (owner 2026-12-07); Ovra's approval decides each of its calls,
/// as it runs outside Claude's auto mode. Claude's own rules (its auto mode, the person's
/// connector and Artifacts settings) then decide each call.
pub(crate) fn reaches(spec: &AgentSpec) -> bool {
    spec.outside_sandbox
        && !spec.contain_commands
        && spec.mode != SessionMode::Research
        && !spec.terminal
}

/// `args` without `--strict-mcp-config`, with `Artifact` in their
/// `--tools` list if they have one, and with every server of `local`
/// (the person's own files, [`local_names`]) that the args' `--mcp-config`
/// does not pass added to `deniedMcpServers` in their `--settings`. Args
/// with no `--settings` get one; args whose `--settings` is no JSON object
/// (a file) stay as they are, strict flag and all.
pub(crate) fn opened(mut args: Vec<OsString>, local: &[String]) -> Vec<OsString> {
    let passed = passed(&args);
    let at = args.iter().position(|a| a == "--settings");
    let settings = match at {
        None => Some(serde_json::json!({})),
        Some(i) => args
            .get(i + 1)
            .and_then(|a| a.to_str())
            .and_then(|a| serde_json::from_str::<Value>(a).ok())
            .filter(Value::is_object),
    };
    let Some(mut settings) = settings else {
        return args;
    };
    args.retain(|a| a != STRICT);
    if let Some(i) = args.iter().position(|a| a == "--tools")
        && let Some(list) = args.get_mut(i + 1)
        && let Some(names) = list.to_str()
        && !names.split(',').any(|n| n == ARTIFACT_TOOL)
    {
        *list = OsString::from(format!("{names},{ARTIFACT_TOOL}"));
    }
    let mut denied: Vec<Value> = Vec::new();
    for name in local {
        if !passed.contains(name) && !denied.iter().any(|d| d["serverName"] == name.as_str()) {
            denied.push(serde_json::json!({ "serverName": name }));
        }
    }
    let at = args.iter().position(|a| a == "--settings");
    if !denied.is_empty() {
        settings["deniedMcpServers"] = Value::Array(denied);
    }
    let value = OsString::from(settings.to_string());
    match at {
        Some(i) if i + 1 < args.len() => args[i + 1] = value,
        _ => args.extend([OsString::from("--settings"), value]),
    }
    args
}

/// The names of the servers `--mcp-config` in `args` passes.
fn passed(args: &[OsString]) -> Vec<String> {
    args.iter()
        .position(|a| a == "--mcp-config")
        .and_then(|i| args.get(i + 1))
        .and_then(|a| a.to_str())
        .and_then(|a| serde_json::from_str::<Value>(a).ok())
        .and_then(|c| {
            c.get("mcpServers")?
                .as_object()
                .map(|m| m.keys().cloned().collect())
        })
        .unwrap_or_default()
}

/// The names of every MCP server Claude could load from the person's
/// files for a session in `cwd`: in the account's state file at
/// `state_file` its user servers and every project's local ones, and each
/// `.mcp.json` from `cwd` up. `None` when one of those files is there but
/// cannot be read (Claude may be rewriting it): the session then keeps
/// `--strict-mcp-config`, as nothing could be denied.
pub(crate) fn local_names(state_file: Option<&Path>, cwd: &Path) -> Option<Vec<String>> {
    let mut names = Vec::new();
    let mut add = |path: &Path, state: bool| -> Option<()> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(()),
            Err(_) => return None,
        };
        let file: Value = serde_json::from_str(&text).ok()?;
        let mut maps = vec![file.get("mcpServers")];
        if state && let Some(Value::Object(projects)) = file.get("projects") {
            maps.extend(projects.values().map(|p| p.get("mcpServers")));
        }
        for servers in maps.into_iter().flatten() {
            names.extend(servers.as_object()?.keys().cloned());
        }
        Some(())
    };
    if let Some(state) = state_file {
        add(state, true)?;
    }
    for dir in cwd.ancestors() {
        add(&dir.join(".mcp.json"), false)?;
    }
    names.sort();
    names.dedup();
    Some(names)
}

/// [`ARTIFACT_VAR`] for the session: `own`, the value Ovra itself was
/// started with, even `0`, else `1`.
pub(crate) fn artifacts(own: Option<&OsStr>) -> (OsString, Option<OsString>) {
    let value = own.map_or_else(|| OsString::from("1"), OsStr::to_owned);
    (OsString::from(ARTIFACT_VAR), Some(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    fn text(args: &[OsString]) -> Vec<String> {
        args.iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn only_sessions_that_run_as_the_person_reach_claude_ai() {
        let mut spec = crate::launch::tests::spec();
        spec.outside_sandbox = true;
        assert!(reaches(&spec));
        for change in [
            |s: &mut AgentSpec| s.outside_sandbox = false,
            |s: &mut AgentSpec| s.contain_commands = true,
            |s: &mut AgentSpec| s.mode = SessionMode::Research,
            |s: &mut AgentSpec| s.terminal = true,
        ] {
            let mut other = spec.clone();
            change(&mut other);
            assert!(!reaches(&other), "{other:?}");
        }
    }

    #[test]
    fn the_strict_flag_goes_and_servers_ovra_did_not_pass_are_denied() {
        let args = os(&[
            "--strict-mcp-config",
            "--mcp-config",
            r#"{"mcpServers":{"ovra":{"type":"sdk","name":"ovra"},"docs":{"command":"d"}}}"#,
            "--settings",
            r#"{"crossSessionInbound":"refuse"}"#,
        ]);
        let local = ["docs", "turned-off", "db", "db"].map(String::from);
        let opened = text(&opened(args, &local));
        insta::assert_snapshot!(opened.join(" "), @r#"--mcp-config {"mcpServers":{"ovra":{"type":"sdk","name":"ovra"},"docs":{"command":"d"}}} --settings {"crossSessionInbound":"refuse","deniedMcpServers":[{"serverName":"turned-off"},{"serverName":"db"}]}"#);
    }

    /// A `--tools` list keeps Claude's Artifacts server out unless it names
    /// it: the Coordinator and a lead at Auto told the person to publish by
    /// hand (2026-12-09).
    #[test]
    fn a_tools_list_names_artifacts_once() {
        let args = os(&["--tools", "Read,ToolSearch", "--strict-mcp-config"]);
        let once = opened(args, &[]);
        assert_eq!(text(&once)[..2], ["--tools", "Read,ToolSearch,Artifact"]);
        assert_eq!(text(&opened(once.clone(), &[]))[..2], text(&once)[..2]);
        let open = os(&["--strict-mcp-config"]);
        assert!(!text(&opened(open, &[])).contains(&"--tools".to_owned()));
    }

    #[test]
    fn args_without_settings_get_them() {
        let args = os(&[
            "--strict-mcp-config",
            "--mcp-config",
            r#"{"mcpServers":{}}"#,
        ]);
        let opened = text(&opened(args.clone(), &["x".to_owned()]));
        assert_eq!(
            opened[2..],
            ["--settings", r#"{"deniedMcpServers":[{"serverName":"x"}]}"#]
        );
        assert!(!text(&super::opened(args, &[])).contains(&STRICT.to_owned()));
        let file = os(&["--strict-mcp-config", "--settings", "settings.json"]);
        assert_eq!(super::opened(file.clone(), &[]), file);
    }

    #[test]
    fn local_names_come_from_the_state_file_and_every_mcp_json_up() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let state = dir.path().join(".claude.json");
        std::fs::write(
            &state,
            serde_json::json!({
                "mcpServers": {"user": {}},
                "projects": {"/a": {"mcpServers": {"local-a": {}}}, "/b": {"history": []}},
            })
            .to_string(),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let root = dir.path().join("p");
        let copy = root.join(".ovra-copies").join("t1");
        std::fs::create_dir_all(&copy).unwrap_or_else(|e| panic!("{e}"));
        let mcp = |dir: &Path, name: &str| {
            std::fs::write(
                dir.join(".mcp.json"),
                serde_json::json!({"mcpServers": {name: {}}}).to_string(),
            )
            .unwrap_or_else(|e| panic!("{e}"))
        };
        mcp(&root, "project");
        mcp(&copy, "copy");
        assert_eq!(
            local_names(Some(&state), &copy),
            Some(
                ["copy", "local-a", "project", "user"]
                    .map(String::from)
                    .to_vec()
            )
        );
        assert_eq!(
            local_names(Some(&dir.path().join("none.json")), &root),
            Some(vec!["project".to_owned()])
        );
        // A file that is there but cannot be read denies nothing: no
        // session goes without the strict flag on it.
        std::fs::write(&state, "{\"mcpServers\": ").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(local_names(Some(&state), &root), None);
        std::fs::write(&state, "{}").unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(root.join(".mcp.json"), "{\"mcpServers\": []}")
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(local_names(Some(&state), &root), None);
    }

    #[test]
    fn the_persons_own_artifact_switch_wins() {
        assert_eq!(artifacts(None), (ARTIFACT_VAR.into(), Some("1".into())));
        assert_eq!(
            artifacts(Some(OsStr::new("0"))),
            (ARTIFACT_VAR.into(), Some("0".into()))
        );
    }
}
