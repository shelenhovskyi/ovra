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
use ovra_core::protocol::catalog::Plugin;
use ovra_core::services::{AgentSpec, CommandLine};
use serde_json::Value;

/// Claude's switch for its Artifacts server in `-p`.
pub(crate) const ARTIFACT_VAR: &str = "CLAUDE_CODE_ARTIFACT";

const STRICT: &str = "--strict-mcp-config";

/// Whether `spec`'s session gets the person's claude.ai connectors and
/// Artifacts, as their own Claude Code session in the folder would: it runs
/// as the person (outside the sandbox, its commands not held in one) and
/// is no research session (which only reads, some of it written by others)
/// or terminal one. Claude's own rules (its auto mode, the person's
/// connector and Artifacts settings) then decide each call.
pub(crate) fn reaches(spec: &AgentSpec) -> bool {
    spec.outside_sandbox
        && !spec.contain_commands
        && spec.mode != SessionMode::Research
        && !spec.terminal
}

/// `args` without `--strict-mcp-config` and with every server of `local`
/// (the person's own files, [`local_names`]) that the args' `--mcp-config`
/// does not pass added to `deniedMcpServers` in their `--settings`. Args
/// with no `--settings` get one.
pub(crate) fn opened(mut args: Vec<OsString>, local: &[String]) -> Vec<OsString> {
    let passed = passed(&args);
    args.retain(|a| a != STRICT);
    let mut denied: Vec<Value> = Vec::new();
    for name in local {
        if !passed.contains(name) && !denied.iter().any(|d| d["serverName"] == name.as_str()) {
            denied.push(serde_json::json!({ "serverName": name }));
        }
    }
    let at = args.iter().position(|a| a == "--settings");
    let mut settings = at
        .and_then(|i| args.get(i + 1))
        .and_then(|a| a.to_str())
        .and_then(|a| serde_json::from_str::<Value>(a).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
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
/// `.mcp.json` from `cwd` up. A file that cannot be read names none (Claude
/// cannot load from it either).
pub(crate) fn local_names(state_file: Option<&Path>, cwd: &Path) -> Vec<String> {
    let mut names = Vec::new();
    let read = |path: &Path| -> Option<Value> {
        serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
    };
    let mut add = |servers: Option<&Value>| {
        if let Some(Value::Object(servers)) = servers {
            names.extend(servers.keys().cloned());
        }
    };
    if let Some(state) = state_file.and_then(read) {
        add(state.get("mcpServers"));
        if let Some(Value::Object(projects)) = state.get("projects") {
            for project in projects.values() {
                add(project.get("mcpServers"));
            }
        }
    }
    for dir in cwd.ancestors() {
        if let Some(file) = read(&dir.join(".mcp.json")) {
            add(file.get("mcpServers"));
        }
    }
    names.sort();
    names.dedup();
    names
}

/// The names Claude gives the MCP servers of `plugins`
/// (`plugin:<plugin>:<server>`), by the plugin's name and by its id's.
pub(crate) fn plugin_names(plugins: &[Plugin]) -> Vec<String> {
    let mut names = Vec::new();
    for plugin in plugins {
        let id = plugin.id.split('@').next().unwrap_or_default();
        for server in &plugin.brings.servers {
            for owner in [plugin.name.as_str(), id] {
                let name = format!("plugin:{owner}:{}", server.name);
                if !owner.is_empty() && !names.contains(&name) {
                    names.push(name);
                }
            }
        }
    }
    names
}

/// `line` with [`ARTIFACT_VAR`]: the person's own value when Ovra was
/// started with one, even `0`, else `1`.
pub(crate) fn with_artifacts(mut line: CommandLine, own: Option<&OsStr>) -> CommandLine {
    let value = own.map_or_else(|| OsString::from("1"), OsStr::to_owned);
    line.env.push((OsString::from(ARTIFACT_VAR), Some(value)));
    line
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
            ["copy", "local-a", "project", "user"]
        );
        std::fs::write(&state, "not json").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(local_names(Some(&state), &root), ["project"]);
        assert_eq!(local_names(None, dir.path()), Vec::<String>::new());
    }

    #[test]
    fn plugin_servers_are_named_as_claude_names_them() {
        let mut plugin = Plugin {
            id: "chrome-devtools-mcp@official".into(),
            name: "devtools".into(),
            ..Plugin::default()
        };
        plugin
            .brings
            .servers
            .push(ovra_core::protocol::catalog::PluginServer {
                name: "chrome-devtools".into(),
                description: String::new(),
                host: None,
            });
        assert_eq!(
            plugin_names(&[plugin]),
            [
                "plugin:devtools:chrome-devtools",
                "plugin:chrome-devtools-mcp:chrome-devtools"
            ]
        );
    }

    #[test]
    fn the_persons_own_artifact_switch_wins() {
        let line = || CommandLine {
            program: "claude".into(),
            args: Vec::new(),
            env: Vec::new(),
            cwd: "/w".into(),
        };
        let value = |line: CommandLine| line.env.last().and_then(|(_, v)| v.clone());
        assert_eq!(value(with_artifacts(line(), None)), Some("1".into()));
        assert_eq!(
            value(with_artifacts(line(), Some(OsStr::new("0")))),
            Some("0".into())
        );
    }
}
