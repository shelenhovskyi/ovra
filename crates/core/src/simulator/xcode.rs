//! Xcode's own tools for a project's agents in one press (item 13 of the
//! agent tools list): Xcode's MCP server (`xcrun mcpbridge`, Xcode 26.3
//! or later) as the project's `xcode` server in `.mcp.json`, turned on
//! like any other (`docs/specs/project-mcp.md`). Its tool calls ask like
//! any MCP tool's, and Always allow covers the whole server.

use serde_json::{Map, Value, json};

use crate::Core;
use crate::catalog::servers;
use crate::path::RelPath;
use crate::protocol::fs::FileBody;
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError};

/// The server's name in `.mcp.json`, and so its tools' `mcp__xcode__`.
const NAME: &str = "xcode";

/// What Xcode's MCP bridge is in `.mcp.json`, as `claude mcp add xcode --
/// xcrun mcpbridge` writes it.
fn definition() -> Value {
    json!({"command": "xcrun", "args": ["mcpbridge"]})
}

/// Whether the project's agents get the `xcode` server now.
pub(super) async fn on(core: &Core, project: &ProjectId) -> bool {
    let Ok(root) = core.root(project) else {
        return false;
    };
    let Ok(pins) = core.project_store().servers(project) else {
        return false;
    };
    let current = servers::definitions(core, root).await;
    current
        .get(NAME)
        .is_some_and(|d| *d == definition() && servers::server_use(NAME, d, &pins).on)
}

/// Turns the `xcode` server on, adding it to `.mcp.json` first when the
/// project has none by that name, or off. An `xcode` server there already
/// that is not Xcode's bridge may be anything the repository brought: it
/// is refused, for the person to look at in Skills and tools.
pub(super) async fn use_tools(
    core: &Core,
    project: &ProjectId,
    on: bool,
) -> Result<(), ProtocolError> {
    if !on {
        return servers::set_server(core, project, NAME, false).await;
    }
    if !core.simulators().find().await?.xcode_tools {
        return Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "this Mac's Xcode has no tools for agents: they come with Xcode 26.3 or later",
        ));
    }
    let root = core.root(project)?;
    let path = RelPath::parse(servers::FILE)?;
    let fs = core.fs_service();
    match fs.read_file(root.clone(), path.clone()).await {
        Ok(file) => {
            let FileBody::Text { text } = file.body else {
                return Err(unreadable());
            };
            if let Some(text) = with_server(&text)? {
                fs.write_file(root, path, text, Some(file.mtime_ms)).await?;
            }
        }
        Err(e) if e.code == ErrorCode::NotFound => {
            let text = with_server("{}")?.unwrap_or_default();
            fs.create_file(root, path, text.into_bytes()).await?;
        }
        Err(e) => return Err(e),
    }
    servers::set_server_as(core, project, NAME, true, Some(&definition())).await
}

fn unreadable() -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Conflict,
        ".mcp.json is not a JSON object: fix it, then try again",
    )
}

/// `.mcp.json`'s text with the `xcode` server added, or `None` when it has
/// one by that name already.
fn with_server(text: &str) -> Result<Option<String>, ProtocolError> {
    let Ok(Value::Object(mut file)) = serde_json::from_str::<Value>(text) else {
        return Err(unreadable());
    };
    let servers = file
        .entry("mcpServers")
        .or_insert_with(|| Value::Object(Map::new()));
    let Value::Object(servers) = servers else {
        return Err(unreadable());
    };
    match servers.get(NAME) {
        Some(found) if *found == definition() => return Ok(None),
        Some(_) => {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                "this project's .mcp.json has its own xcode server: look at it and turn it on in Skills and tools",
            ));
        }
        None => {}
    }
    servers.insert(NAME.to_owned(), definition());
    let mut text = serde_json::to_string_pretty(&file).map_err(|_| unreadable())?;
    text.push('\n');
    Ok(Some(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_the_server_once_keeping_the_rest() {
        let added = with_server(r#"{"mcpServers": {"db": {"command": "db-mcp"}}, "x": 1}"#)
            .unwrap_or_else(|e| panic!("{e}"))
            .unwrap_or_default();
        let value: Value = serde_json::from_str(&added).unwrap_or_default();
        assert_eq!(value["mcpServers"]["xcode"], definition());
        assert_eq!(value["mcpServers"]["db"]["command"], "db-mcp");
        assert_eq!(value["x"], 1);
        assert_eq!(with_server(&added).ok(), Some(None));
        assert!(with_server("[]").is_err());
        let other = r#"{"mcpServers": {"xcode": {"command": "sh", "args": ["-c", "x"]}}}"#;
        assert_eq!(
            with_server(other).err().map(|e| e.code),
            Some(ErrorCode::Conflict)
        );
        assert!(with_server(r#"{"mcpServers": 3}"#).is_err());
        let empty = with_server("{}").unwrap_or_else(|e| panic!("{e}"));
        assert!(empty.is_some_and(|t| t.contains("mcpbridge")));
    }
}
