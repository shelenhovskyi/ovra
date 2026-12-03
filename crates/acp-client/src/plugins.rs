//! Gemini's extensions and Codex's plugins as the person installed them
//! (`docs/specs/plugins.md`), read from their folders to show what each
//! brings. Ovra does not turn these on or off yet.

use std::path::{Path, PathBuf};

use ovra_core::plugin_parts;
use ovra_core::protocol::agents::AgentKind;
use ovra_core::protocol::catalog::{Plugin, PluginBrings};
use serde_json::Value;

const MAX_BYTES: u64 = 1 << 20;
const MAX_PLUGINS: usize = 200;
const MAX_NAMES: usize = 100;
const MAX_DEPTH: usize = 3;

/// `~/.gemini/extensions/<name>/gemini-extension.json`, under
/// `GEMINI_CLI_HOME` when set.
pub(crate) fn gemini(home: &Path) -> Vec<Plugin> {
    let dir = home.join(".gemini/extensions");
    let mut found = Vec::new();
    for root in folders(&dir) {
        let Some(manifest) = json(&root.join("gemini-extension.json")) else {
            continue;
        };
        let text = |key: &str| {
            manifest
                .get(key)
                .and_then(Value::as_str)
                .map(plugin_parts::shorten)
        };
        let Some(name) = text("name").or_else(|| file_name(&root)) else {
            continue;
        };
        let mut brings = parts(&root);
        brings.commands = toml_commands(&root.join("commands"));
        brings.servers = plugin_parts::servers(manifest.get("mcpServers").unwrap_or(&Value::Null));
        let context = text("contextFileName").unwrap_or_else(|| "GEMINI.md".into());
        if root.join(&context).is_file() {
            brings.other.push(format!("Instructions ({context})"));
        }
        found.push(Plugin {
            agent: AgentKind::Gemini,
            id: name.clone(),
            name,
            version: text("version"),
            description: text("description"),
            yours: true,
            brings,
            ..Plugin::default()
        });
    }
    found.truncate(MAX_PLUGINS);
    found
}

/// `<codex home>/plugins/cache/<marketplace>/<plugin>/<version>/`, the
/// newest version of each, on unless `config.toml` turns it off.
pub(crate) fn codex(codex_home: &Path) -> Vec<Plugin> {
    let config = std::fs::read_to_string(codex_home.join("config.toml"))
        .ok()
        .and_then(|t| toml::from_str::<toml::Table>(&t).ok())
        .unwrap_or_default();
    let mut found = Vec::new();
    for market in folders(&codex_home.join("plugins/cache")) {
        for plugin in folders(&market) {
            let Some(root) = folders(&plugin).into_iter().last() else {
                continue;
            };
            let (Some(market), Some(name)) = (file_name(&market), file_name(&plugin)) else {
                continue;
            };
            let id = format!("{name}@{market}");
            let manifest = json(&root.join("plugin.json"))
                .or_else(|| json(&root.join(".codex-plugin/plugin.json")))
                .unwrap_or(Value::Null);
            let text = |key: &str| {
                manifest
                    .get(key)
                    .and_then(Value::as_str)
                    .map(plugin_parts::shorten)
            };
            let mut brings = parts(&root);
            let servers = json(&root.join("mcp.json"))
                .or_else(|| json(&root.join(".mcp.json")))
                .map(|f| f.get("mcpServers").cloned().unwrap_or(f))
                .unwrap_or(Value::Null);
            brings.servers = plugin_parts::servers(&servers);
            let off = config
                .get("plugins")
                .and_then(|p| p.get(&id))
                .and_then(|p| p.get("enabled"))
                .and_then(toml::Value::as_bool)
                == Some(false);
            found.push(Plugin {
                agent: AgentKind::Codex,
                id,
                name,
                marketplace: Some(market),
                version: text("version").or_else(|| file_name(&root)),
                description: text("description"),
                yours: !off,
                brings,
                ..Plugin::default()
            });
        }
    }
    found.truncate(MAX_PLUGINS);
    found
}

/// Skills, subagents and hooks, which both lay out alike.
fn parts(root: &Path) -> PluginBrings {
    let skills = folders(&root.join("skills"))
        .into_iter()
        .filter(|d| d.join("SKILL.md").is_file())
        .filter_map(|d| file_name(&d))
        .collect();
    let subagents = std::fs::read_dir(root.join("agents"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.strip_suffix(".md").map(str::to_owned)
        })
        .collect();
    PluginBrings {
        skills: names(skills),
        subagents: names(subagents),
        hooks: json(&root.join("hooks/hooks.json"))
            .map(|f| plugin_parts::hooks(&f))
            .unwrap_or_default(),
        ..PluginBrings::default()
    }
}

/// `commands/git/ship.toml` is `/git:ship`.
fn toml_commands(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![(dir.to_path_buf(), String::new(), 0)];
    while let Some((folder, prefix, depth)) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            if path.is_dir() && depth < MAX_DEPTH {
                folders.push((path, format!("{prefix}{name}:"), depth + 1));
            } else if let Some(stem) = name.strip_suffix(".toml") {
                found.push(format!("/{prefix}{stem}"));
            }
        }
    }
    names(found)
}

/// The folders in `dir`, sorted.
fn folders(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    found.sort();
    found.truncate(MAX_PLUGINS);
    found
}

fn file_name(path: &Path) -> Option<String> {
    path.file_name().map(|n| n.to_string_lossy().into_owned())
}

fn names(mut found: Vec<String>) -> Vec<String> {
    found.sort();
    found.dedup();
    found.truncate(MAX_NAMES);
    found
}

fn json(path: &Path) -> Option<Value> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(root: &Path, path: &str, text: &str) {
        let file = root.join(path);
        std::fs::create_dir_all(file.parent().unwrap_or(root)).ok();
        std::fs::write(file, text).ok();
    }

    #[test]
    fn gemini_extensions_and_codex_plugins() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let home = dir.path();
        let ext = ".gemini/extensions/sec";
        put(
            home,
            &format!("{ext}/gemini-extension.json"),
            r#"{"name": "security", "version": "1.0.0", "description": "Checks",
                "mcpServers": {"scan": {"command": "node", "args": ["${extensionPath}/s.js"]}}}"#,
        );
        put(
            home,
            &format!("{ext}/commands/sec/scan.toml"),
            "prompt = 'x'",
        );
        put(home, &format!("{ext}/skills/audit/SKILL.md"), "---\n---\n");
        put(home, &format!("{ext}/GEMINI.md"), "rules");
        let found = gemini(home);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "security");
        assert_eq!(found[0].brings.commands, ["/sec:scan"]);
        assert_eq!(found[0].brings.skills, ["audit"]);
        assert_eq!(
            found[0].brings.servers[0].description,
            "node ${extensionPath}/s.js"
        );
        assert_eq!(found[0].brings.other, ["Instructions (GEMINI.md)"]);

        let codex_home = home.join(".codex");
        put(
            &codex_home,
            "plugins/cache/acme/lint/1.0.0/plugin.json",
            "{}",
        );
        put(
            &codex_home,
            "plugins/cache/acme/lint/1.2.0/plugin.json",
            r#"{"name": "lint", "description": "Lints"}"#,
        );
        put(
            &codex_home,
            "plugins/cache/acme/lint/1.2.0/mcp.json",
            r#"{"mcpServers": {"docs": {"type": "streamable-http", "url": "https://docs.example.com/mcp"}}}"#,
        );
        put(
            &codex_home,
            "config.toml",
            "[plugins.\"lint@acme\"]\nenabled = false\n",
        );
        let found = codex(&codex_home);
        assert_eq!(found[0].id, "lint@acme");
        assert_eq!(found[0].version.as_deref(), Some("1.2.0"));
        assert!(!found[0].yours);
        assert_eq!(
            found[0].brings.servers[0].host.as_deref(),
            Some("docs.example.com")
        );
    }
}
