//! The MCP servers of the person's own Claude account
//! (`docs/specs/person-env.md`): Claude Code keeps them in the account's
//! state file, `~/.claude.json` for the default account and `.claude.json`
//! in an account's own folder, as user servers (`mcpServers`) and the local
//! ones of each project (`projects["<root>"].mcpServers`). Only those two
//! objects are read; the core decides which a session gets.

use std::path::{Path, PathBuf};

use ovra_core::services::OwnServer;
use serde_json::{Map, Value};

use crate::claude_lists::CLAUDE_LISTS;

/// The state file of the account at `config_dir`, or of the default
/// account in `home`.
pub(crate) fn state_file(config_dir: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
    match config_dir {
        Some(dir) => Some(dir.join(CLAUDE_LISTS.state_file)),
        None => home.map(|h| h.join(CLAUDE_LISTS.state_file)),
    }
}

/// The servers `text` (a state file) gives sessions in `root`: user ones,
/// then local ones, a local one replacing a user one of the same name.
/// Nothing for a file that is not JSON.
pub(crate) fn read(text: &str, root: &Path) -> Vec<OwnServer> {
    let Ok(Value::Object(mut state)) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let mut found: Vec<OwnServer> = Vec::new();
    let mut add = |servers: Option<Value>, local: bool| {
        let Some(Value::Object(servers)) = servers else {
            return;
        };
        for (name, definition) in servers {
            if !definition.is_object() {
                continue;
            }
            found.retain(|s| s.name != name);
            found.push(OwnServer {
                name,
                definition,
                local,
            });
        }
    };
    add(state.remove("mcpServers"), false);
    let local = state
        .remove("projects")
        .and_then(|p| match p {
            Value::Object(projects) => this_project(projects, root),
            _ => None,
        })
        .and_then(|mut p| p.remove("mcpServers"));
    add(local, true);
    found
}

/// The entry of `projects` for `root`, as written or followed through
/// links.
fn this_project(mut projects: Map<String, Value>, root: &Path) -> Option<Map<String, Value>> {
    let real = std::fs::canonicalize(root).ok();
    let names = [Some(root), real.as_deref()];
    names
        .into_iter()
        .flatten()
        .filter_map(Path::to_str)
        // Claude writes Windows paths with `/`.
        .flat_map(|name| {
            let slashes = cfg!(windows).then(|| name.replace('\\', "/"));
            std::iter::once(name.to_owned()).chain(slashes)
        })
        .find_map(|name| match projects.remove(&name) {
            Some(Value::Object(project)) => Some(project),
            _ => None,
        })
}

/// The servers of the account at `config_dir` for sessions in `root`;
/// none when its state file cannot be read.
pub(crate) fn of(config_dir: Option<&Path>, home: Option<&Path>, root: &Path) -> Vec<OwnServer> {
    state_file(config_dir, home)
        .and_then(|file| std::fs::read_to_string(file).ok())
        .map(|text| read(&text, root))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_user_servers_and_this_projects_local_ones_only() {
        let state = json!({
            "oauthAccount": {"emailAddress": "x"},
            "mcpServers": {
                "docs": {"command": "npx", "args": ["docs"]},
                "db": {"command": "user-db"},
                "broken": "not an object",
            },
            "projects": {
                "/work/a": {"mcpServers": {"db": {"command": "local-db"}}, "history": []},
                "/work/b": {"mcpServers": {"other": {"command": "b"}}},
            },
        });
        let found = read(&state.to_string(), Path::new("/work/a"));
        let names: Vec<_> = found.iter().map(|s| (s.name.as_str(), s.local)).collect();
        assert_eq!(names, [("docs", false), ("db", true)]);
        assert_eq!(found[1].definition, json!({"command": "local-db"}));
        assert!(read("not json", Path::new("/work/a")).is_empty());
        assert!(read("{}", Path::new("/work/a")).is_empty());
    }

    #[test]
    fn a_root_reached_through_a_link_finds_its_entry() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let real = std::fs::canonicalize(dir.path()).unwrap_or_else(|e| panic!("{e}"));
        let project = real.join("p");
        std::fs::create_dir(&project).unwrap_or_else(|e| panic!("{e}"));
        #[cfg(unix)]
        {
            let state = json!({"projects": {
                project.to_string_lossy(): {"mcpServers": {"db": {"command": "db"}}}}});
            let link = real.join("link");
            std::os::unix::fs::symlink(&project, &link).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(read(&state.to_string(), &link).len(), 1);
        }
        #[cfg(windows)]
        {
            let windows =
                json!({"projects": {"C:/w/a": {"mcpServers": {"db": {"command": "db"}}}}});
            assert_eq!(read(&windows.to_string(), Path::new("C:\\w\\a")).len(), 1);
        }
    }

    #[test]
    fn projects_that_are_not_an_object_give_no_local_servers() {
        let odd = json!({"projects": ["/w/a"], "mcpServers": {"x": {"command": "x"}}});
        assert_eq!(read(&odd.to_string(), Path::new("/w/a")).len(), 1);
    }

    #[test]
    fn the_state_file_is_in_the_accounts_folder_or_the_home_folder() {
        assert_eq!(
            state_file(Some(Path::new("/h/.claude-work")), Some(Path::new("/h"))),
            Some(PathBuf::from("/h/.claude-work/.claude.json"))
        );
        assert_eq!(
            state_file(None, Some(Path::new("/h"))),
            Some(PathBuf::from("/h/.claude.json"))
        );
        assert_eq!(state_file(None, None), None);
    }
}
