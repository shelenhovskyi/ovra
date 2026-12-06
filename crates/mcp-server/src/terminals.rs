//! The `term_*` tools: terminals an agent types into (`Core::term_open`
//! and its siblings). The screen is what a program wrote, so the core
//! wraps it as untrusted data.

use ovra_core::Core;
use ovra_core::protocol::terminals::TerminalId;
use ovra_core::services::ToolCaller;
use serde::Deserialize;
use serde_json::Value;

use crate::calls::{failed, parse};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Open {
    command: String,
    description: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Send {
    id: String,
    keys: Vec<String>,
    #[serde(default)]
    literal: bool,
    wait_ms: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Screen {
    id: String,
    #[serde(default)]
    history: usize,
    #[serde(default)]
    wait_ms: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Id {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reload {
    id: String,
    #[serde(default)]
    full: bool,
}

/// Runs the terminal tool `name`; `None` when there is no such tool.
pub(crate) async fn call(
    core: &Core,
    caller: &ToolCaller,
    name: &str,
    arguments: Value,
) -> Option<Result<String, String>> {
    Some(match name {
        "term_open" => open(core, caller, arguments).await,
        "term_send" => send(core, caller, arguments).await,
        "term_screen" => screen(core, caller, arguments).await,
        "term_close" => close(core, caller, arguments).await,
        "app_reload" => reload(core, caller, arguments).await,
        "app_devtools" => devtools(core, caller, arguments).await,
        _ => return None,
    })
}

async fn open(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let Open {
        command,
        description,
    } = parse(arguments)?;
    core.term_open(caller, &command, &description)
        .await
        .map_err(failed)
}

async fn send(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let Send {
        id,
        keys,
        literal,
        wait_ms,
    } = parse(arguments)?;
    core.term_send(caller, &TerminalId(id), &keys, literal, wait_ms)
        .await
        .map_err(failed)
}

async fn screen(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let Screen {
        id,
        history,
        wait_ms,
    } = parse(arguments)?;
    core.term_screen(caller, &TerminalId(id), history, wait_ms)
        .await
        .map_err(failed)
}

async fn close(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let Id { id } = parse(arguments)?;
    core.term_close(caller, &TerminalId(id))
        .await
        .map_err(failed)
}

async fn reload(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let Reload { id, full } = parse(arguments)?;
    core.app_reload(caller, &TerminalId(id), full)
        .await
        .map_err(failed)
}

async fn devtools(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let Id { id } = parse(arguments)?;
    core.app_devtools(caller, &TerminalId(id))
        .await
        .map_err(failed)
}
