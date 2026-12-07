//! The `desktop_*` tools (`docs/specs/desktop-apps.md`): desktop apps the
//! agent launched, driven over DevTools or Accessibility. `Core::
//! desktop_launch` asks the person unless the project's switch (the
//! `DesktopApps` rule) is on.

use ovra_core::Core;
use ovra_core::services::{DesktopAction, ToolCaller};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::calls::{failed, parse};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Launch {
    command: Vec<String>,
    cwd: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct App {
    app: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Click {
    app: String,
    r#ref: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Type {
    app: String,
    r#ref: Option<String>,
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    app: String,
    key: String,
}

fn text(content: String) -> Vec<Value> {
    vec![json!({"type": "text", "text": content})]
}

/// Runs the desktop tool `name`; `None` when there is no such tool.
pub(crate) async fn call(
    core: &Core,
    caller: &ToolCaller,
    name: &str,
    arguments: Value,
) -> Option<Result<Vec<Value>, String>> {
    Some(match name {
        "desktop_launch" => launch(core, caller, arguments).await.map(text),
        "desktop_snapshot" => snapshot(core, caller, arguments).await.map(text),
        "desktop_click" => click(core, caller, arguments).await.map(text),
        "desktop_type" => type_text(core, caller, arguments).await.map(text),
        "desktop_key" => key(core, caller, arguments).await.map(text),
        "desktop_screenshot" => screenshot(core, caller, arguments).await,
        "desktop_close" => close(core, caller, arguments).map(text),
        _ => return None,
    })
}

async fn launch(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let Launch { command, cwd } = parse(arguments)?;
    let app = core
        .desktop_launch(caller, &command, cwd.as_deref())
        .await
        .map_err(failed)?;
    Ok(json!({"app": app.id.0, "name": app.name, "kind": app.kind}).to_string())
}

async fn snapshot(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let App { app } = parse(arguments)?;
    core.desktop_snapshot(caller, &app).await.map_err(failed)
}

async fn act(
    core: &Core,
    caller: &ToolCaller,
    app: &str,
    action: DesktopAction,
) -> Result<String, String> {
    core.desktop_act(caller, app, action)
        .await
        .map_err(failed)?;
    Ok("done; take a new desktop_snapshot to see the result".to_owned())
}

async fn click(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let Click { app, r#ref } = parse(arguments)?;
    act(core, caller, &app, DesktopAction::Click { target: r#ref }).await
}

async fn type_text(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let Type { app, r#ref, text } = parse(arguments)?;
    act(
        core,
        caller,
        &app,
        DesktopAction::Type {
            target: r#ref,
            text,
        },
    )
    .await
}

async fn key(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let Key { app, key } = parse(arguments)?;
    act(core, caller, &app, DesktopAction::Key { key }).await
}

async fn screenshot(
    core: &Core,
    caller: &ToolCaller,
    arguments: Value,
) -> Result<Vec<Value>, String> {
    let App { app } = parse(arguments)?;
    let data = core
        .desktop_screenshot(caller, &app)
        .await
        .map_err(failed)?;
    Ok(vec![
        json!({"type": "image", "data": data, "mimeType": "image/png"}),
    ])
}

fn close(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<String, String> {
    let App { app } = parse(arguments)?;
    core.desktop_close(caller, &app).map_err(failed)?;
    Ok(json!({"closed": app}).to_string())
}
