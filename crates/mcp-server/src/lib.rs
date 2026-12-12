//! Ovra's IDE tools for agents: an MCP server spoken over JSON-RPC. The
//! runtime passes it each message a session sends to the `ovra` server
//! (`docs/specs/orchestration.md`).
//! Contract: `ovra_core::services::IdeTools`.
//!
//! The tool definitions in `tools.json` are an API other areas and agents
//! depend on: changing them needs a human review. Each `tools/call` becomes
//! a call of the core (`Core::spawn_agent` and its siblings), which checks
//! the caller's role and its task's limits.

mod board;
mod browser;
mod browser_data;
mod calls;
mod code;
mod db;
mod debug;
mod desktop;
mod diff;
mod filter;
mod logs;
mod servers;
mod simulator;
mod terminals;
mod tunnel;

use ovra_core::Core;
use ovra_core::services::{BoxFuture, IdeTools, ToolCaller, ToolRole};
use serde_json::{Value, json};

/// The tool definitions, MCP `tools/list` shape, each with its `group`
/// (dropped before an agent sees it). A tool loads into an agent's context
/// at start only with `_meta` `anthropic/alwaysLoad`; Claude finds every
/// other one through its tool search when a step needs it
/// (`docs/specs/tool-groups.md`).
const TOOLS: &str = include_str!("tools.json");

/// One line per tool group: the server's instructions, which tell an agent
/// what to search for.
const GROUPS: &str = include_str!("groups.json");

/// MCP protocol revisions this server speaks, newest first.
const PROTOCOL_VERSIONS: [&str; 2] = ["2025-11-25", "2025-06-18"];

const METHOD_NOT_FOUND: i64 = -32601;

/// Tools every role may call; the coordinator may call all of them.
const SHARED_TOOLS: [&str; 53] = [
    "request_review",
    "start_task",
    "show_image",
    "about_ovra",
    "react",
    "open_in_ui",
    "clean_up_copies",
    "claim",
    "release",
    "ask",
    "answer",
    "request_settings_change",
    "propose_agreement",
    "post",
    "read_board",
    "reply_on_pr",
    "server_list",
    "server_start",
    "server_stop",
    "server_restart",
    "server_logs",
    "browser_open",
    "browser_navigate",
    "browser_click",
    "browser_type",
    "browser_press_key",
    "browser_wait_for",
    "browser_close",
    "browser_snapshot",
    "browser_console",
    "browser_network",
    "browser_screenshot",
    "browser_inspect",
    "browser_hover",
    "browser_tap",
    "browser_scroll",
    "browser_drag",
    "browser_select",
    "browser_point",
    "browser_resize",
    "browser_sizes",
    "browser_metrics",
    "browser_record",
    "browser_diff",
    "browser_audit",
    "browser_route",
    "browser_eval",
    "browser_request",
    "browser_har",
    "browser_conditions",
    "browser_storage",
    "browser_profile",
    "logs_read",
];

/// Tools only a worker may call: a coordinator has no changes of its own
/// to push, runs no commands (in a terminal neither), and hands simulator
/// (ADR 0023) and database work (`docs/specs/databases.md`) to a worker.
const WORKER_TOOLS: [&str; 56] = [
    "push",
    "commit",
    "merge",
    "run_long",
    "simulator_list",
    "simulator_boot",
    "simulator_shutdown",
    "simulator_screenshot",
    "simulator_tap",
    "simulator_swipe",
    "simulator_type",
    "simulator_key",
    "simulator_home",
    "simulator_install",
    "simulator_launch",
    "simulator_type_password",
    "simulator_logs",
    "simulator_crashes",
    "simulator_ui",
    "simulator_set",
    "simulator_privacy",
    "simulator_push",
    "simulator_open_url",
    "simulator_profile",
    "term_open",
    "term_send",
    "term_screen",
    "term_close",
    "app_reload",
    "app_devtools",
    "db_list",
    "db_schema",
    "db_query",
    "db_exec",
    "db_snapshot",
    "db_restore",
    "ext_check",
    "ext_try",
    "ext_logs",
    "profile_run",
    "browser_components",
    "tunnel_open",
    "tunnel_close",
    "desktop_launch",
    "desktop_snapshot",
    "desktop_click",
    "desktop_type",
    "desktop_key",
    "desktop_screenshot",
    "desktop_close",
    "run_code",
    "debug_start",
    "debug_break",
    "debug_continue",
    "debug_stack",
    "debug_eval",
];

/// The IDE tools server.
#[derive(Debug)]
pub struct IdeServer {
    tools: Vec<Value>,
    groups: Vec<Value>,
}

impl IdeServer {
    pub fn new() -> Self {
        let tools = serde_json::from_str(TOOLS).unwrap_or_default();
        let groups = serde_json::from_str(GROUPS).unwrap_or_default();
        Self { tools, groups }
    }

    /// The tools `role` may see and call, with their groups.
    pub(crate) fn grouped_for(&self, role: ToolRole) -> impl Iterator<Item = &Value> {
        self.tools.iter().filter(move |tool| {
            let name = tool["name"].as_str().unwrap_or("");
            match role {
                ToolRole::Coordinator => !WORKER_TOOLS.contains(&name),
                ToolRole::Worker => SHARED_TOOLS.contains(&name) || WORKER_TOOLS.contains(&name),
            }
        })
    }

    /// The tools `role` may see and call, as `tools/list` gives them.
    fn tools_for(&self, role: ToolRole) -> Vec<Value> {
        self.grouped_for(role)
            .map(|tool| {
                let mut tool = tool.clone();
                if let Some(fields) = tool.as_object_mut() {
                    fields.remove("group");
                }
                tool
            })
            .collect()
    }

    /// The server's instructions for `role`: one line for each group it
    /// has a tool of, so an agent knows what its tool search can find.
    fn instructions(&self, role: ToolRole) -> String {
        let mut text = String::from(
            "Ovra's tools for this task. Most load when you search for them: use a group's words, e.g. \"browser click\".",
        );
        for group in &self.groups {
            let name = group["name"].as_str().unwrap_or("");
            if self.grouped_for(role).any(|t| t["group"] == name) {
                let about = group["about"].as_str().unwrap_or("");
                text.push_str(&format!("\n- {name}: {about}"));
            }
        }
        text
    }

    /// The arguments `name` takes, as one line for a call that got them
    /// wrong, such as one made before the tool's definition loaded: the
    /// next call then needs no search.
    fn arguments_of(&self, role: ToolRole, name: &str) -> Option<String> {
        let tool = self.grouped_for(role).find(|t| t["name"] == name)?;
        let schema = &tool["inputSchema"];
        let required = schema["required"].as_array().cloned().unwrap_or_default();
        let taken: Vec<String> = schema["properties"]
            .as_object()?
            .iter()
            .map(|(arg, about)| {
                let kind = about["type"].as_str().unwrap_or("value");
                if required.iter().any(|r| r == arg) {
                    format!("{arg} ({kind}, required)")
                } else {
                    format!("{arg} ({kind})")
                }
            })
            .collect();
        Some(if taken.is_empty() {
            format!("{name} takes no arguments.")
        } else {
            format!("{name} takes: {}.", taken.join(", "))
        })
    }

    async fn answer(
        &self,
        core: Core,
        caller: &ToolCaller,
        method: &str,
        params: &Value,
    ) -> Result<Value, Value> {
        match method {
            "initialize" => {
                let asked = params["protocolVersion"].as_str().unwrap_or("");
                let version = PROTOCOL_VERSIONS
                    .into_iter()
                    .find(|v| *v == asked)
                    .unwrap_or(PROTOCOL_VERSIONS[0]);
                Ok(json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": "ovra", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": self.instructions(caller.role),
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": self.tools_for(caller.role)})),
            "tools/call" => {
                let name = params["name"].as_str().unwrap_or("");
                let known = self
                    .tools_for(caller.role)
                    .iter()
                    .any(|t| t["name"] == name);
                let arguments = params["arguments"].clone();
                let result = if !known {
                    Err(format!("unknown tool: {name}"))
                } else if let Some(answer) =
                    code::call(self, &core, caller, name, arguments.clone()).await
                {
                    answer
                } else {
                    dispatch(&core, caller, name, arguments).await
                };
                Ok(match result {
                    Ok(content) => json!({"content": fitted(content)}),
                    Err(text) => {
                        let text = match self.arguments_of(caller.role, name) {
                            Some(taken) if text.starts_with(calls::INVALID_ARGUMENTS) => {
                                format!("{text}. {taken}")
                            }
                            _ => text,
                        };
                        json!({"content": [{"type": "text", "text": text}], "isError": true})
                    }
                })
            }
            _ => Err(
                json!({"code": METHOD_NOT_FOUND, "message": format!("unknown method: {method}")}),
            ),
        }
    }
}

/// Runs one of Ovra's tools for `caller`, as a direct call or a script's.
async fn dispatch(
    core: &Core,
    caller: &ToolCaller,
    name: &str,
    arguments: Value,
) -> Result<Vec<Value>, String> {
    let text = |answer: Result<String, String>| {
        answer.map(|text| vec![json!({"type": "text", "text": text})])
    };
    if let Some(answer) = browser::call(core, caller, name, arguments.clone()).await {
        // A key Ovra typed on a page never comes back in what it reads.
        match answer {
            Ok(items) => Ok(core.browser_clean(caller, items).await),
            Err(error) => Err(core.browser_clean_error(caller, error).await),
        }
    } else if let Some(answer) = simulator::call(core, caller, name, arguments.clone()).await {
        answer
    } else if let Some(answer) = terminals::call(core, caller, name, arguments.clone()).await {
        text(answer)
    } else if let Some(answer) = logs::call(core, caller, name, arguments.clone()).await {
        text(answer)
    } else if let Some(answer) = db::call(core, caller, name, arguments.clone()).await {
        text(answer)
    } else if let Some(answer) = tunnel::call(core, caller, name, arguments.clone()).await {
        text(answer)
    } else if let Some(answer) = desktop::call(core, caller, name, arguments.clone()).await {
        answer
    } else if let Some(answer) = debug::call(core, caller, name, arguments.clone()).await {
        text(answer)
    } else {
        text(calls::call(core, caller, name, arguments).await)
    }
}

/// Most characters of text one tool answer carries, below the reader's
/// own limit for a tool result (Claude Code's is 25,000 tokens), which
/// otherwise drops the whole answer.
pub(crate) const ANSWER_CHARS: usize = 60_000;

/// The wrapper around text written by others (`ovra_core::untrusted`):
/// text inside it can hold neither mark, as it is escaped.
const OPEN: &str = "<untrusted ";
const CLOSE: &str = "</untrusted>";

/// `content` with each text longer than [`ANSWER_CHARS`] cut in its
/// middle, saying so, so that its start and end still reach the agent.
fn fitted(mut content: Vec<Value>) -> Vec<Value> {
    for item in &mut content {
        let Some(text) = item["text"].as_str() else {
            continue;
        };
        if let Some(cut) = cut_middle(text) {
            item["text"] = json!(cut);
        }
    }
    content
}

/// `text` without its middle, when longer than [`ANSWER_CHARS`]. Ovra's
/// note on the cut always stands outside any `<untrusted>` wrapper, and
/// text kept from inside one stays inside one: a wrapper the cut opens
/// is closed before the note, and one it leaves open again after it.
fn cut_middle(text: &str) -> Option<String> {
    let count = text.chars().count();
    if count <= ANSWER_CHARS {
        return None;
    }
    let note = format!(
        "\n[Ovra cut {} characters of this answer, too long for you to read at once: ask for less, such as a smaller limit, a part or a filter]\n",
        count - ANSWER_CHARS
    );
    // Room for the marks the cut may add.
    let keep = ANSWER_CHARS - note.chars().count() - CLOSE.len() - OPEN.len() - 20;
    let byte = |chars: usize| {
        text.char_indices()
            .nth(chars)
            .map_or(text.len(), |(at, _)| at)
    };
    let mut head = byte(keep * 2 / 3);
    let mut tail = byte(count - (keep - keep * 2 / 3));
    // Neither end splits a mark.
    for (at, mark) in text.match_indices(OPEN).chain(text.match_indices(CLOSE)) {
        let end = if mark == OPEN {
            text[at..].find('>').map_or(text.len(), |e| at + e + 1)
        } else {
            at + mark.len()
        };
        if (at + 1..end).contains(&head) {
            head = at;
        }
        if (at + 1..end).contains(&tail) {
            // An opening mark stays whole, with its origin.
            tail = if mark == OPEN { at } else { end };
        }
    }
    let inside = |part: &str| part.matches(OPEN).count() > part.matches(CLOSE).count();
    let mut out = String::from(&text[..head]);
    if inside(&text[..head]) {
        out.push_str(CLOSE);
    }
    out.push_str(&note);
    if inside(&text[..tail]) {
        out.push_str("<untrusted origin=\"cut\">");
    }
    out.push_str(&text[tail..]);
    Some(out)
}

impl Default for IdeServer {
    fn default() -> Self {
        Self::new()
    }
}

impl IdeTools for IdeServer {
    fn handle(
        &self,
        core: Core,
        caller: ToolCaller,
        message: Value,
    ) -> BoxFuture<'_, Option<Value>> {
        Box::pin(async move {
            // Notifications (no id) need no answer.
            let id = message.get("id")?.clone();
            let method = message["method"].as_str().unwrap_or("");
            Some(
                match self.answer(core, &caller, method, &message["params"]).await {
                    Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
                    Err(error) => json!({"jsonrpc": "2.0", "id": id, "error": error}),
                },
            )
        })
    }
}

#[cfg(test)]
mod tests;
