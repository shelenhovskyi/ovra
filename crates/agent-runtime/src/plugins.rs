//! The Claude plugins an account installed (`docs/specs/plugins.md`), read
//! from its folder: `plugins/installed_plugins.json` for where each one
//! is, `settings.json` for whether the person turned it on, and each
//! plugin's own files for what it brings. Nothing runs to list them.

use std::path::{Component, Path, PathBuf};

use ovra_core::plugin_parts;
use ovra_core::protocol::agents::AgentKind;
use ovra_core::protocol::catalog::{Plugin, PluginBrings};
use ovra_core::services::SessionPlugins;
use serde_json::{Map, Value};

/// Files bigger than this are not read.
const MAX_BYTES: u64 = 1 << 20;
/// Plugins listed per account.
const MAX_PLUGINS: usize = 200;
/// Names listed per kind and plugin.
const MAX_NAMES: usize = 100;

/// Every plugin `installed_plugins.json` lists for the whole account (its
/// `user` installs; project installs belong to their project's files).
pub(crate) fn installed(account: &Path) -> Vec<Plugin> {
    let Some(list) = json(&account.join("plugins/installed_plugins.json")) else {
        return Vec::new();
    };
    let enabled = json(&account.join("settings.json"))
        .and_then(|s| s.get("enabledPlugins").cloned())
        .unwrap_or(Value::Null);
    let mut found = Vec::new();
    for (id, installs) in list
        .get("plugins")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let Some(install) = installs
            .as_array()
            .into_iter()
            .flatten()
            .find(|i| i.get("scope").and_then(Value::as_str) == Some("user"))
        else {
            continue;
        };
        let Some(path) = install.get("installPath").and_then(Value::as_str) else {
            continue;
        };
        let (name, marketplace) = match id.split_once('@') {
            Some((name, market)) => (name, Some(market.to_owned())),
            None => (id.as_str(), None),
        };
        let mut plugin = read(Path::new(path));
        plugin.agent = AgentKind::Claude;
        plugin.id = id.clone();
        if plugin.name.is_empty() {
            plugin.name = name.to_owned();
        }
        plugin.marketplace = marketplace;
        plugin.version = plugin.version.or_else(|| {
            install
                .get("version")
                .and_then(Value::as_str)
                .map(str::to_owned)
        });
        plugin.yours = enabled.get(id).and_then(Value::as_bool) == Some(true);
        found.push(plugin);
        if found.len() == MAX_PLUGINS {
            break;
        }
    }
    found
}

/// The ids `installed_plugins.json` lists with a `user` install.
pub(crate) fn installed_ids(account: &Path) -> Vec<String> {
    let Some(list) = json(&account.join("plugins/installed_plugins.json")) else {
        return Vec::new();
    };
    list.get("plugins")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(_, installs)| {
            installs
                .as_array()
                .into_iter()
                .flatten()
                .any(|i| i.get("scope").and_then(Value::as_str) == Some("user"))
        })
        .map(|(id, _)| id.clone())
        .collect()
}

/// The `enabledPlugins` of a session's `--settings`
/// (`docs/specs/plugins.md`): `false` for each plugin turned off here, and
/// for every installed plugin that is off in the person's own settings
/// either `true` (turned on here, a task session, and with a sandbox or
/// nothing that runs by itself) or `false`, so no project settings turn it
/// on where Ovra would not.
pub(crate) fn enabled(
    plugins: &SessionPlugins,
    account: Option<&Path>,
    sandboxed: bool,
) -> Map<String, Value> {
    let mut map: Map<String, Value> = plugins
        .off
        .iter()
        .map(|id| (id.clone(), Value::Bool(false)))
        .collect();
    let installed = account.map(installed).unwrap_or_default();
    for plugin in installed.iter().filter(|p| !p.yours) {
        let on =
            plugins.widen && plugins.on.contains(&plugin.id) && (sandboxed || !plugin.runs_code);
        map.insert(plugin.id.clone(), Value::Bool(on));
    }
    map
}

/// A plugin folder: `.claude-plugin/plugin.json` and the default
/// component folders, with the manifest's own paths where it names them.
pub(crate) fn read(root: &Path) -> Plugin {
    if !root.is_dir() {
        return Plugin {
            problem: Some("Its folder could not be read.".into()),
            runs_code: true,
            ..Plugin::default()
        };
    }
    let manifest_path = root.join(".claude-plugin/plugin.json");
    let manifest = if manifest_path.exists() {
        match json(&manifest_path) {
            Some(manifest) => manifest,
            None => {
                return Plugin {
                    problem: Some("Its plugin.json could not be read.".into()),
                    runs_code: true,
                    ..Plugin::default()
                };
            }
        }
    } else {
        Value::Null
    };
    let text = |key: &str| {
        manifest
            .get(key)
            .and_then(Value::as_str)
            .map(plugin_parts::shorten)
    };
    let paths = |key: &str, default: &str| -> Vec<PathBuf> {
        let named: Vec<PathBuf> = match manifest.get(key) {
            Some(Value::String(p)) => vec![inside(root, p)].into_iter().flatten().collect(),
            Some(Value::Array(list)) => list
                .iter()
                .filter_map(Value::as_str)
                .filter_map(|p| inside(root, p))
                .collect(),
            _ => Vec::new(),
        };
        // Skills add to the default folder; the others replace it.
        if named.is_empty() || key == "skills" {
            std::iter::once(root.join(default)).chain(named).collect()
        } else {
            named
        }
    };
    let mut files = Vec::new();
    let mut brings = PluginBrings {
        skills: skills(&paths("skills", "skills"), &mut files),
        commands: markdown(&paths("commands", "commands"), &mut files)
            .into_iter()
            .map(|n| format!("/{n}"))
            .collect(),
        subagents: markdown(&paths("agents", "agents"), &mut files),
        ..PluginBrings::default()
    };
    // Anything that may hold hooks counts, read or not: Ovra cannot tell
    // every form `claude` accepts, so it fails closed.
    let mut runs_code = manifest.get("hooks").is_some()
        || root.join("hooks").exists()
        || root.join(".lsp.json").exists()
        || manifest.get("lspServers").is_some()
        || root.join("monitors").exists()
        || root.join("bin").exists()
        || frontmatter_hooks(&files)
        || manifest.get("monitors").is_some()
        || manifest
            .get("experimental")
            .is_some_and(|e| e.get("monitors").is_some());
    match manifest.get("hooks") {
        Some(Value::Object(_)) => brings.hooks = plugin_parts::hooks(&manifest["hooks"]),
        Some(Value::String(p)) => {
            if let Some(file) = inside(root, p).and_then(|f| json(&f)) {
                brings.hooks = plugin_parts::hooks(&file);
            }
        }
        _ => {}
    }
    if let Some(file) = json(&root.join("hooks/hooks.json")) {
        brings.hooks.extend(plugin_parts::hooks(&file));
    }
    runs_code |= !brings.hooks.is_empty();
    let mut servers = json(&root.join(".mcp.json"))
        .map(|f| f.get("mcpServers").cloned().unwrap_or(f))
        .unwrap_or(Value::Null);
    match manifest.get("mcpServers") {
        Some(Value::Object(inline)) => merge(&mut servers, inline),
        Some(Value::String(p)) => {
            if let Some(file) = inside(root, p).and_then(|f| json(&f)) {
                let map = file.get("mcpServers").cloned().unwrap_or(file);
                if let Some(map) = map.as_object() {
                    merge(&mut servers, map);
                }
            }
        }
        _ => {}
    }
    brings.servers = plugin_parts::servers(&servers);
    if root.join(".lsp.json").is_file() || manifest.get("lspServers").is_some() {
        brings.other.push("Language servers".into());
    }
    if root.join("bin").is_dir() {
        brings.other.push("Commands on the agent's PATH".into());
    }
    if runs_code && root.join("monitors").exists() {
        brings.other.push("Background monitors".into());
    }
    Plugin {
        name: text("name").unwrap_or_default(),
        version: text("version"),
        description: text("description"),
        brings,
        runs_code,
        ..Plugin::default()
    }
}

fn merge(servers: &mut Value, more: &serde_json::Map<String, Value>) {
    if !servers.is_object() {
        *servers = Value::Object(serde_json::Map::new());
    }
    if let Some(map) = servers.as_object_mut() {
        for (name, server) in more {
            map.insert(name.clone(), server.clone());
        }
    }
}

/// `./x` under `root`, never outside it: only plain names after `./`.
fn inside(root: &Path, path: &str) -> Option<PathBuf> {
    let rest = Path::new(path.strip_prefix("./")?);
    rest.components()
        .all(|c| matches!(c, Component::Normal(_)))
        .then(|| root.join(rest))
}

/// `<dir>/<name>/SKILL.md` names, and the folder itself when it is a skill;
/// each `SKILL.md` goes in `files`.
fn skills(dirs: &[PathBuf], files: &mut Vec<PathBuf>) -> Vec<String> {
    let mut found = Vec::new();
    for dir in dirs {
        if dir.join("SKILL.md").is_file() {
            files.push(dir.join("SKILL.md"));
            found.extend(dir.file_name().map(|n| n.to_string_lossy().into_owned()));
            continue;
        }
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let file = entry.path().join("SKILL.md");
            if file.is_file() {
                files.push(file);
                found.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
    }
    names(found)
}

/// `.md` file names (without `.md`) in each of `paths`, a folder or a file;
/// each file goes in `files`.
fn markdown(paths: &[PathBuf], files: &mut Vec<PathBuf>) -> Vec<String> {
    let mut found = Vec::new();
    for path in paths {
        if path.is_file() {
            files.push(path.clone());
            found.extend(stem(path));
            continue;
        }
        for entry in std::fs::read_dir(path).into_iter().flatten().flatten() {
            let file = entry.path();
            if file.is_file() {
                found.extend(stem(&file));
                files.push(file);
            }
        }
    }
    names(found)
}

/// Files whose frontmatter is checked for hooks; more counts as hooks.
const MAX_SCANNED: usize = 500;

/// Whether a skill, command or subagent file has `hooks` in its
/// frontmatter, which `claude` runs; a file too big to read, or too many
/// files, counts as yes.
fn frontmatter_hooks(files: &[PathBuf]) -> bool {
    files.len() > MAX_SCANNED
        || files.iter().any(|file| {
            let Ok(meta) = std::fs::metadata(file) else {
                return false;
            };
            if meta.len() > MAX_BYTES {
                return true;
            }
            let text = std::fs::read_to_string(file).unwrap_or_default();
            let mut lines = text.lines();
            lines.next().is_some_and(|l| l.trim_end() == "---")
                && lines
                    .take_while(|l| l.trim_end() != "---")
                    .any(|l| l.trim_start().starts_with("hooks:"))
        })
}

fn stem(file: &Path) -> Option<String> {
    let name = file.file_name()?.to_string_lossy();
    name.strip_suffix(".md").map(str::to_owned)
}

fn names(mut found: Vec<String>) -> Vec<String> {
    found.sort();
    found.dedup();
    found.truncate(MAX_NAMES);
    found
}

pub(crate) fn json(path: &Path) -> Option<Value> {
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
    fn lists_what_each_installed_plugin_brings() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let account = dir.path();
        let demo = account.join("plugins/cache/mk/demo/1.0.0");
        let off = account.join("plugins/cache/mk/off/2.0.0");
        let quiet = account.join("plugins/cache/mk/quiet/1");
        let hooked = account.join("plugins/cache/mk/hooked/1");
        put(
            account,
            "plugins/installed_plugins.json",
            &serde_json::json!({"version": 2, "plugins": {
                "demo@mk": [{"scope": "user", "installPath": demo, "version": "1.0.0"}],
                "off@mk": [{"scope": "user", "installPath": off, "version": "2.0.0"}],
                "quiet@mk": [{"scope": "user", "installPath": quiet}],
                "hooked@mk": [{"scope": "user", "installPath": hooked}],
                "gone@mk": [{"scope": "user", "installPath": account.join("nowhere")}],
                "elsewhere@mk": [{"scope": "project", "installPath": off, "projectPath": "/x"}]
            }})
            .to_string(),
        );
        put(
            account,
            "settings.json",
            r#"{"enabledPlugins": {"demo@mk": true, "off@mk": false}}"#,
        );
        put(
            &demo,
            ".claude-plugin/plugin.json",
            r#"{"name": "demo", "description": "Demo", "commands": "./cmds",
                "mcpServers": {"docs": {"type": "http", "url": "https://docs.example.com/mcp"}}}"#,
        );
        put(&demo, "skills/hello/SKILL.md", "---\nname: hello\n---\n");
        put(&demo, "commands/ignored.md", "replaced by ./cmds");
        put(&demo, "cmds/ship.md", "ship");
        put(&demo, "agents/helper.md", "help");
        put(
            &demo,
            "hooks/hooks.json",
            r#"{"hooks": {"PostToolUse": [{"matcher": "Edit", "hooks": [{"type": "command", "command": "npx lint"}]}]}}"#,
        );
        put(
            &demo,
            ".mcp.json",
            r#"{"mcpServers": {"local": {"command": "srv"}}}"#,
        );
        put(&demo, "bin/tool", "");
        put(&off, ".claude-plugin/plugin.json", "{ not json");
        put(
            &quiet,
            "skills/tidy/SKILL.md",
            "---\nname: tidy\n---\nhooks: not frontmatter\n",
        );
        put(
            &hooked,
            "commands/go.md",
            "---\ndescription: go\nhooks:\n  Stop: []\n---\n",
        );

        let found = installed(account);
        assert_eq!(found.len(), 5);
        let runs = |id: &str| found.iter().find(|p| p.id == id).map(|p| p.runs_code);
        assert_eq!(runs("quiet@mk"), Some(false));
        assert_eq!(runs("hooked@mk"), Some(true));
        // A folder that cannot be read fails closed.
        assert_eq!(runs("gone@mk"), Some(true));
        let demo = found
            .iter()
            .find(|p| p.id == "demo@mk")
            .cloned()
            .unwrap_or_default();
        assert!(demo.yours);
        assert_eq!(demo.marketplace.as_deref(), Some("mk"));
        assert_eq!(demo.brings.skills, ["hello"]);
        assert_eq!(demo.brings.commands, ["/ship"]);
        assert_eq!(demo.brings.subagents, ["helper"]);
        assert_eq!(demo.brings.hooks[0].command, "npx lint");
        let servers: Vec<_> = demo
            .brings
            .servers
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(servers, ["docs", "local"]);
        assert_eq!(demo.brings.other, ["Commands on the agent's PATH"]);
        let off = found
            .iter()
            .find(|p| p.id == "off@mk")
            .cloned()
            .unwrap_or_default();
        assert!(!off.yours);
        assert_eq!(off.name, "off");
        assert_eq!(off.version.as_deref(), Some("2.0.0"));
        assert!(off.problem.is_some());
        // `off` cannot be read, so Ovra takes it as running code.
        assert!(off.runs_code);
        let choices = SessionPlugins {
            off: vec!["demo@mk".into()],
            on: vec!["off@mk".into(), "missing@mk".into()],
            widen: true,
        };
        let sandboxed = enabled(&choices, Some(account), true);
        assert_eq!(
            Value::Object(sandboxed),
            serde_json::json!({"demo@mk": false, "off@mk": true, "quiet@mk": false,
                "hooked@mk": false, "gone@mk": false})
        );
        // Without a sandbox, or for a coordinator, it stays off whatever
        // the project's settings say.
        for (widen, sandboxed) in [(true, false), (false, true)] {
            let shown = enabled(
                &SessionPlugins {
                    widen,
                    ..choices.clone()
                },
                Some(account),
                sandboxed,
            );
            assert_eq!(
                Value::Object(shown),
                serde_json::json!({"demo@mk": false, "off@mk": false, "quiet@mk": false,
                    "hooked@mk": false, "gone@mk": false})
            );
        }
        assert_eq!(inside(account, "./C:/x").is_some(), !cfg!(windows));
        assert_eq!(inside(account, "../x"), None);
        assert_eq!(inside(account, "./a/../../x"), None);
        assert_eq!(inside(account, "/etc"), None);
    }
}
