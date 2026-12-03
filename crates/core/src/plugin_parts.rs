//! What a plugin's files say it brings, from their parsed JSON: the
//! runtimes read the files (`docs/specs/plugins.md`), this only reads
//! values, so Claude's plugins, Gemini's extensions and Codex's plugins are
//! described alike.

use serde_json::Value;

use crate::protocol::catalog::{PluginHook, PluginServer};

/// Longest description kept, in characters.
const MAX_TEXT: usize = 300;
/// Hooks and servers kept per file.
const MAX_PARTS: usize = 100;

/// The hooks of a `hooks.json` (`{"hooks": {Event: [{matcher, hooks:
/// [{type, command}]}]}}`) or of the event map itself.
pub fn hooks(file: &Value) -> Vec<PluginHook> {
    let events = file.get("hooks").unwrap_or(file);
    let mut found = Vec::new();
    for (event, groups) in events.as_object().into_iter().flatten() {
        for group in groups.as_array().into_iter().flatten() {
            let matcher = group
                .get("matcher")
                .and_then(Value::as_str)
                .filter(|m| !m.is_empty() && *m != "*")
                .map(shorten);
            for hook in group
                .get("hooks")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let command = ["command", "prompt", "url"]
                    .iter()
                    .find_map(|key| hook.get(key).and_then(Value::as_str))
                    .map(shorten)
                    .unwrap_or_default();
                found.push(PluginHook {
                    event: shorten(event),
                    matcher: matcher.clone(),
                    command,
                });
            }
        }
    }
    found.truncate(MAX_PARTS);
    found
}

/// The servers of an `mcpServers` map: what each runs, or its URL and
/// host. Never an `env` or header value.
pub fn servers(map: &Value) -> Vec<PluginServer> {
    let mut found: Vec<PluginServer> = map
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, server)| {
            let text = |key: &str| server.get(key).and_then(Value::as_str);
            let url = ["url", "httpUrl", "serverUrl"].iter().find_map(|k| text(k));
            let description = match text("command") {
                Some(command) => {
                    let args = server
                        .get("args")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str);
                    std::iter::once(command.to_owned())
                        .chain(without_values(args))
                        .collect::<Vec<_>>()
                        .join(" ")
                }
                None => url.map(without_login).unwrap_or_default(),
            };
            PluginServer {
                name: shorten(name),
                description: shorten(&description),
                host: url.and_then(host),
            }
        })
        .collect();
    found.truncate(MAX_PARTS);
    found
}

/// `host[:port]` of an `http(s)://` URL, without a user name or password.
fn host(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit('@').next()?;
    (!authority.is_empty()).then(|| authority.to_lowercase())
}

/// Arguments with what may be a key left out: the value after `=`, and
/// the argument after a flag that names a key, token, secret or password.
fn without_values<'a>(args: impl Iterator<Item = &'a str>) -> Vec<String> {
    let secret = |flag: &str| {
        let flag = flag.to_lowercase();
        flag.starts_with('-')
            && ["key", "token", "secret", "pass", "auth", "cred"]
                .iter()
                .any(|w| flag.contains(w))
    };
    let mut shown = Vec::new();
    let mut hide_next = false;
    for arg in args {
        if hide_next {
            shown.push("…".to_owned());
            hide_next = false;
        } else if let Some((flag, _)) = arg.split_once('=') {
            shown.push(format!("{flag}=…"));
        } else {
            hide_next = secret(arg);
            shown.push(without_login(arg));
        }
    }
    shown
}

/// The URL without a user name and password before its host, and without
/// its query and fragment, where keys often ride.
pub fn without_login(url: &str) -> String {
    let url = url.split(['?', '#']).next().unwrap_or(url);
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_owned();
    };
    let end = rest.find('/').unwrap_or(rest.len());
    match rest[..end].rfind('@') {
        Some(at) => format!("{scheme}://{}", &rest[at + 1..]),
        None => url.to_owned(),
    }
}

/// Text cut to [`MAX_TEXT`] characters, with `…` when cut.
pub fn shorten(text: &str) -> String {
    let text = text.trim();
    match text.char_indices().nth(MAX_TEXT) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hooks_and_servers_read_alike() {
        let file = json!({"hooks": {"PostToolUse": [
            {"matcher": "Edit|Write", "hooks": [{"type": "command", "command": "npx lint"}]},
            {"matcher": "*", "hooks": [{"type": "prompt", "prompt": "Check it"}]}
        ]}});
        let found = hooks(&file);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].matcher.as_deref(), Some("Edit|Write"));
        assert_eq!(found[0].command, "npx lint");
        assert_eq!(found[1].matcher, None);
        assert_eq!(hooks(&file["hooks"]), found);

        let servers = servers(&json!({
            "docs": {"type": "http", "url": "https://u:p@Docs.Example.com:8443/mcp", "headers": {"X": "secret"}},
            "local": {"command": "${CLAUDE_PLUGIN_ROOT}/srv", "args": ["--x", "--api-key=secret", "--token", "secret", "https://me:secret@h.example/x"], "env": {"KEY": "secret"}}
        }));
        assert_eq!(servers[0].host.as_deref(), Some("docs.example.com:8443"));
        assert_eq!(
            servers[1].description,
            "${CLAUDE_PLUGIN_ROOT}/srv --x --api-key=… --token … https://h.example/x"
        );
        assert_eq!(servers[0].description, "https://Docs.Example.com:8443/mcp");
        assert!(!format!("{servers:?}").contains("secret"));
    }
}
