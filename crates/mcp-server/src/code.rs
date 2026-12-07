//! `run_code` (`docs/specs/code-mode.md`): an agent's script calls Ovra's
//! tools as Python functions, and `find_api` in it lists them. The core decides which
//! tools a script may call and records each call; here a call goes the same
//! way as a direct one.

use std::sync::{Mutex, PoisonError};

use ovra_core::Core;
use ovra_core::services::{BoxFuture, CodeHost, ToolCaller, ToolRole};
use serde_json::{Value, json};

use crate::IdeServer;

/// Answers `run_code`; `None` for any other tool.
pub(crate) async fn call(
    server: &IdeServer,
    core: &Core,
    caller: &ToolCaller,
    name: &str,
    arguments: Value,
) -> Option<Result<Vec<Value>, String>> {
    match name {
        "run_code" => {
            let code = arguments["code"].as_str().unwrap_or("");
            Some(Ok(run_code(server, core, caller, code).await))
        }
        _ => None,
    }
}

fn text(text: String) -> Value {
    json!({"type": "text", "text": text})
}

/// The tools of `role` a script may call, with their groups.
fn scriptable(server: &IdeServer, role: ToolRole) -> impl Iterator<Item = &Value> {
    server
        .grouped_for(role)
        .filter(|tool| ovra_core::callable_from_code(tool["name"].as_str().unwrap_or("")))
}

/// `secret()`, found with `browser_type`: the core gives it to a script
/// that may type (`docs/specs/code-mode.md`).
const SECRET_LINE: &str = "secret(*, name: str)  # A handle for the project's key name; Ovra types the key only as the whole text of browser_type on a page of the key's own site.";

/// One line per tool that matches `words`: a group's name, or every word
/// in the tool's name or description.
pub(crate) fn find_api(server: &IdeServer, role: ToolRole, words: &str) -> String {
    let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    let lines: Vec<String> = scriptable(server, role)
        .filter(|tool| {
            let group = tool["group"].as_str().unwrap_or("");
            let about = format!(
                "{} {}",
                tool["name"].as_str().unwrap_or(""),
                tool["description"].as_str().unwrap_or("")
            )
            .to_lowercase()
            .replace('_', " ");
            words.iter().any(|w| w == group) || words.iter().all(|w| about.contains(w.as_str()))
        })
        .map(signature)
        .collect();
    let mut lines = lines;
    if lines.iter().any(|l| l.starts_with("browser_type(")) {
        lines.push(SECRET_LINE.to_owned());
    }
    if lines.is_empty() {
        let mut groups: Vec<&str> = scriptable(server, role)
            .filter_map(|t| t["group"].as_str())
            .collect();
        groups.dedup();
        return format!("No tool matches. Groups: {}.", groups.join(", "));
    }
    lines.join("\n")
}

/// `name(*, a: str, b: int = None)  # first sentence of the description`.
pub(crate) fn signature(tool: &Value) -> String {
    let schema = &tool["inputSchema"];
    let required: Vec<&str> = schema["required"]
        .as_array()
        .map(|r| r.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let mut params: Vec<String> = Vec::new();
    if let Some(properties) = schema["properties"].as_object() {
        let mut fields: Vec<(&String, &Value)> = properties.iter().collect();
        // Required ones first, as Python wants them before the defaults.
        fields.sort_by_key(|(name, _)| !required.contains(&name.as_str()));
        for (name, field) in fields {
            let kind = python_type(field);
            if required.contains(&name.as_str()) {
                params.push(format!("{name}: {kind}"));
            } else {
                params.push(format!("{name}: {kind} = None"));
            }
        }
    }
    let name = tool["name"].as_str().unwrap_or("");
    let description = tool["description"].as_str().unwrap_or("");
    let first = description
        .split_once(". ")
        .map_or(description, |(first, _)| first)
        .trim_end_matches('.');
    if params.is_empty() {
        format!("{name}()  # {first}")
    } else {
        format!("{name}(*, {})  # {first}", params.join(", "))
    }
}

fn python_type(field: &Value) -> String {
    if let Some(choices) = field["enum"].as_array() {
        return choices
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("|");
    }
    let kind = match &field["type"] {
        Value::Array(kinds) => kinds
            .iter()
            .find_map(|k| k.as_str().filter(|k| *k != "null"))
            .unwrap_or(""),
        kind => kind.as_str().unwrap_or(""),
    };
    match kind {
        "string" => "str".to_owned(),
        "integer" => "int".to_owned(),
        "number" => "float".to_owned(),
        "boolean" => "bool".to_owned(),
        "array" => format!("list[{}]", python_type(&field["items"])),
        "object" => "dict".to_owned(),
        _ => "Any".to_owned(),
    }
}

/// Runs `code`; answers its result and printed text as JSON, then the
/// images its calls returned.
async fn run_code(server: &IdeServer, core: &Core, caller: &ToolCaller, code: &str) -> Vec<Value> {
    let functions: Vec<String> = scriptable(server, caller.role)
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .chain([FIND_API.to_owned()])
        .collect();
    let host = Host {
        server,
        core,
        caller,
        images: Mutex::default(),
    };
    let outcome = core.run_code(caller, code, &functions, &host).await;
    let mut answer = match outcome.result {
        Ok(result) => json!({"result": result}),
        Err(error) => json!({"error": error}),
    };
    if !outcome.printed.is_empty() {
        answer["printed"] = Value::String(outcome.printed);
    }
    let mut content = vec![text(answer.to_string())];
    content.extend(
        host.images
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner),
    );
    content
}

/// The script's own function that lists the tools it may call.
const FIND_API: &str = "find_api";

/// The most images one script brings back.
const MAX_IMAGES: usize = 4;

/// Passes a script's calls to the tools.
struct Host<'a> {
    server: &'a IdeServer,
    core: &'a Core,
    caller: &'a ToolCaller,
    images: Mutex<Vec<Value>>,
}

impl CodeHost for Host<'_> {
    fn call<'a>(&'a self, name: &'a str, arguments: Value) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            if name == FIND_API {
                let words = arguments["words"].as_str().unwrap_or("");
                return Ok(Value::String(find_api(
                    self.server,
                    self.caller.role,
                    words,
                )));
            }
            let content = crate::dispatch(self.core, self.caller, name, arguments).await?;
            let mut values: Vec<Value> = Vec::new();
            for block in content {
                match block["type"].as_str() {
                    Some("text") => {
                        let text = block["text"].as_str().unwrap_or("");
                        values.push(
                            serde_json::from_str(text)
                                .unwrap_or_else(|_| Value::String(text.to_owned())),
                        );
                    }
                    Some("image") => {
                        let mut images = self.images.lock().unwrap_or_else(PoisonError::into_inner);
                        if images.len() < MAX_IMAGES {
                            images.push(block);
                            values.push(Value::String(format!(
                                "[image {} comes with the result]",
                                images.len()
                            )));
                        } else {
                            values.push(Value::String("[image left out]".to_owned()));
                        }
                    }
                    _ => values.push(block),
                }
            }
            Ok(match values.len() {
                1 => values.remove(0),
                _ => Value::Array(values),
            })
        })
    }
}
