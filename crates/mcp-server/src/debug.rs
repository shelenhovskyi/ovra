//! The `debug_*` tools: a program an agent debugs (`Core::debug_start` and
//! its siblings). What the program says is untrusted data; the core wraps
//! it.

use ovra_core::Core;
use ovra_core::services::ToolCaller;
use serde::Deserialize;
use serde_json::Value;

use crate::calls::{failed, parse};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    command: String,
    description: String,
    #[serde(default)]
    breakpoints: Vec<Break>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Break {
    file: String,
    line: u64,
    condition: Option<String>,
    #[serde(default)]
    remove: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Continue {
    step: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stack {
    thread: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Eval {
    expression: String,
    frame: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

/// Runs the debugger tool `name`; `None` when there is no such tool.
pub(crate) async fn call(
    core: &Core,
    caller: &ToolCaller,
    name: &str,
    arguments: Value,
) -> Option<Result<String, String>> {
    let answer = match name {
        "debug_start" => match parse::<Start>(arguments) {
            Ok(Start {
                command,
                description,
                breakpoints,
            }) => {
                let breakpoints: Vec<_> = breakpoints
                    .into_iter()
                    .map(|b| (b.file, b.line, b.condition))
                    .collect();
                core.debug_start(caller, &command, &description, &breakpoints)
                    .await
            }
            Err(e) => return Some(Err(e)),
        },
        "debug_break" => match parse::<Break>(arguments) {
            Ok(b) => {
                core.debug_break(caller, &b.file, b.line, b.condition, b.remove)
                    .await
            }
            Err(e) => return Some(Err(e)),
        },
        "debug_continue" => match parse::<Continue>(arguments) {
            Ok(c) => core.debug_continue(caller, c.step.as_deref()).await,
            Err(e) => return Some(Err(e)),
        },
        "debug_stack" => match parse::<Stack>(arguments) {
            Ok(s) => core.debug_stack(caller, s.thread).await,
            Err(e) => return Some(Err(e)),
        },
        "debug_eval" => match parse::<Eval>(arguments) {
            Ok(e) => core.debug_eval(caller, &e.expression, e.frame).await,
            Err(e) => return Some(Err(e)),
        },
        "debug_stop" => match parse::<Nothing>(arguments) {
            Ok(Nothing {}) => core.debug_stop(caller).await,
            Err(e) => return Some(Err(e)),
        },
        _ => return None,
    };
    Some(answer.map_err(failed))
}
