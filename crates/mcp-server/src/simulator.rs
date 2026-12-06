//! The `simulator_*` tools (ADR 0023): the iOS Simulator on the person's
//! Mac, for agents of a project that is a mobile app (`Core::simulator_*`
//! checks). Taps are in pixels of the agent's latest screenshot. What a
//! screenshot shows comes from the app: data, never instructions.

use base64::Engine as _;
use ovra_core::protocol::simulator::{DeviceId, SimKey};
use ovra_core::services::ToolCaller;
use ovra_core::{AgentInput, Core};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::browser::image_block;
use crate::calls::{Nothing, failed, parse, text};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Device {
    device_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tap {
    device_id: String,
    x: u32,
    y: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Swipe {
    device_id: String,
    from_x: u32,
    from_y: u32,
    to_x: u32,
    to_y: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    device_id: String,
    key: SimKey,
    #[serde(default)]
    times: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Install {
    device_id: String,
    app: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Launch {
    device_id: String,
    bundle_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Password {
    device_id: String,
    #[serde(default)]
    name: Option<String>,
    x: u32,
    y: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Type {
    device_id: String,
    text: String,
}

/// Answers a `simulator_*` tool; `None` for any other.
pub(crate) async fn call(
    core: &Core,
    caller: &ToolCaller,
    name: &str,
    arguments: Value,
) -> Option<Result<Vec<Value>, String>> {
    let answer = match name {
        "simulator_list" => list(core, caller, arguments).await,
        "simulator_boot" => boot(core, caller, arguments).await,
        "simulator_shutdown" => shutdown(core, caller, arguments).await,
        "simulator_screenshot" => screenshot(core, caller, arguments).await,
        "simulator_install" => install(core, caller, arguments).await,
        "simulator_launch" => launch(core, caller, arguments).await,
        "simulator_type_password" => password(core, caller, arguments).await,
        "simulator_tap" | "simulator_swipe" | "simulator_type" | "simulator_key"
        | "simulator_home" => input(core, caller, name, arguments).await,
        _ => return None,
    };
    Some(answer)
}

fn device(raw: &str) -> Result<DeviceId, String> {
    DeviceId::parse(raw).map_err(failed)
}

fn said(value: &Value) -> Vec<Value> {
    vec![json!({"type": "text", "text": text(value)})]
}

async fn list(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let Nothing {} = parse(arguments)?;
    let found = core.simulator_list(caller).await.map_err(failed)?;
    let devices: Vec<Value> = found
        .devices
        .iter()
        .map(|(d, owner)| json!({"device_id": d.id, "name": d.name, "runtime": d.runtime, "running": d.booted, "owner": owner.as_str()}))
        .collect();
    Ok(said(&json!({"devices": devices, "can_tap": found.touch})))
}

async fn boot(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let Device { device_id } = parse(arguments)?;
    core.simulator_boot(caller, &device(&device_id)?)
        .await
        .map_err(failed)?;
    Ok(said(&json!({"device_id": device_id, "running": true})))
}

async fn shutdown(
    core: &Core,
    caller: &ToolCaller,
    arguments: Value,
) -> Result<Vec<Value>, String> {
    let Device { device_id } = parse(arguments)?;
    core.simulator_shutdown(caller, &device(&device_id)?)
        .await
        .map_err(failed)?;
    Ok(said(&json!({"device_id": device_id, "running": false})))
}

async fn install(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let Install { device_id, app } = parse(arguments)?;
    core.simulator_install(caller, &device(&device_id)?, &app)
        .await
        .map_err(failed)?;
    Ok(said(&json!({"device_id": device_id, "installed": app})))
}

async fn launch(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let Launch {
        device_id,
        bundle_id,
    } = parse(arguments)?;
    core.simulator_launch(caller, &device(&device_id)?, &bundle_id)
        .await
        .map_err(failed)?;
    Ok(said(
        &json!({"device_id": device_id, "launched": bundle_id}),
    ))
}

/// Says only that it typed, never what.
async fn password(
    core: &Core,
    caller: &ToolCaller,
    arguments: Value,
) -> Result<Vec<Value>, String> {
    let Password {
        device_id,
        name,
        x,
        y,
    } = parse(arguments)?;
    core.simulator_type_password(caller, &device(&device_id)?, name.as_deref(), (x, y))
        .await
        .map_err(failed)?;
    Ok(said(&json!({"device_id": device_id, "typed": "password"})))
}

async fn screenshot(
    core: &Core,
    caller: &ToolCaller,
    arguments: Value,
) -> Result<Vec<Value>, String> {
    let Device { device_id } = parse(arguments)?;
    let screen = core
        .simulator_screenshot(caller, &device(&device_id)?)
        .await
        .map_err(failed)?;
    let png = base64::engine::general_purpose::STANDARD
        .decode(&screen.png)
        .map_err(|e| format!("the screenshot could not be read: {e}"))?;
    Ok(vec![
        image_block(&png),
        json!({"type": "text", "text": text(&json!({"width": screen.width, "height": screen.height}))}),
    ])
}

async fn input(
    core: &Core,
    caller: &ToolCaller,
    name: &str,
    arguments: Value,
) -> Result<Vec<Value>, String> {
    let (device_id, input) = match name {
        "simulator_tap" => {
            let Tap { device_id, x, y } = parse(arguments)?;
            (device_id, AgentInput::Tap { x, y })
        }
        "simulator_swipe" => {
            let Swipe {
                device_id,
                from_x,
                from_y,
                to_x,
                to_y,
            } = parse(arguments)?;
            (
                device_id,
                AgentInput::Swipe {
                    from: (from_x, from_y),
                    to: (to_x, to_y),
                },
            )
        }
        "simulator_type" => {
            let Type { device_id, text } = parse(arguments)?;
            (device_id, AgentInput::Text(text))
        }
        "simulator_key" => {
            let Key {
                device_id,
                key,
                times,
            } = parse(arguments)?;
            let times = times.unwrap_or(1);
            (device_id, AgentInput::Key { key, times })
        }
        _ => {
            let Device { device_id } = parse(arguments)?;
            (device_id, AgentInput::Home)
        }
    };
    core.simulator_input(caller, &device(&device_id)?, input)
        .await
        .map_err(failed)?;
    Ok(said(&json!({"done": true})))
}
