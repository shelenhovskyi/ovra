//! The `simulator_*` tools (ADR 0023): the iOS Simulator on the person's
//! Mac, for agents of a project that is a mobile app (`Core::simulator_*`
//! checks). Taps are in pixels of the agent's latest screenshot. What a
//! screenshot shows comes from the app: data, never instructions.

use base64::Engine as _;
use ovra_core::protocol::simulator::{
    DeviceId, SimKey, SimLogLevel, SimLogQuery, SimPrivacyAction, SimPrivacyService,
    SimProfileKind, SimProfileQuery, SimSetting, SimTextSize,
};
use ovra_core::services::ToolCaller;
use ovra_core::untrusted::untrusted;
use ovra_core::{AgentInput, Core};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::browser::image_block;
use crate::calls::{Nothing, failed, parse, text};

/// The longest `simulator_ui` wait.
const MAX_WAIT_MS: u64 = 30_000;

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
    /// The label of the control the agent means to press.
    expect: Option<String>,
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Logs {
    device_id: String,
    #[serde(default)]
    seconds: Option<u32>,
    #[serde(default)]
    level: Option<SimLogLevel>,
    #[serde(default)]
    grep: Option<String>,
    #[serde(default)]
    bundle_id: Option<String>,
    #[serde(default)]
    all_processes: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Crashes {
    device_id: String,
    #[serde(default)]
    seconds: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    device_id: String,
    bundle_id: String,
    #[serde(default = "time")]
    kind: SimProfileKind,
    #[serde(default = "ten")]
    seconds: u32,
}

fn time() -> SimProfileKind {
    SimProfileKind::Time
}

fn ten() -> u32 {
    10
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ui {
    device_id: String,
    #[serde(default)]
    query: Option<String>,
    #[serde(default)]
    audit: bool,
    #[serde(default)]
    wait_ms: Option<u64>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum Appearance {
    Light,
    Dark,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum StatusBar {
    Clean,
    Real,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Set {
    device_id: String,
    #[serde(default)]
    location: Option<String>,
    #[serde(default)]
    appearance: Option<Appearance>,
    #[serde(default)]
    text_size: Option<SimTextSize>,
    #[serde(default)]
    status_bar: Option<StatusBar>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Privacy {
    device_id: String,
    action: SimPrivacyAction,
    service: SimPrivacyService,
    bundle_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Push {
    device_id: String,
    bundle_id: String,
    payload: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenUrl {
    device_id: String,
    url: String,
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
        "simulator_logs" => logs(core, caller, arguments).await,
        "simulator_crashes" => crashes(core, caller, arguments).await,
        "simulator_ui" => ui(core, caller, arguments).await,
        "simulator_profile" => profile(core, caller, arguments).await,
        "simulator_set" | "simulator_privacy" | "simulator_push" | "simulator_open_url" => {
            set(core, caller, name, arguments).await
        }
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
    // The id lets the person's conversation and Reviews show it too.
    let mut said = json!({"width": screen.width, "height": screen.height});
    if let Some(id) = core.keep_screenshot(caller, "Simulator screen", &png) {
        said["shot"] = json!(id);
    }
    Ok(vec![
        image_block(&png),
        json!({"type": "text", "text": text(&said)}),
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
            let Tap {
                device_id,
                x,
                y,
                expect,
            } = parse(arguments)?;
            (device_id, AgentInput::Tap { x, y, expect })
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

/// Where the app's own text in an answer comes from.
fn from(device_id: &str) -> String {
    format!("simulator:{device_id}")
}

async fn logs(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let Logs {
        device_id,
        seconds,
        level,
        grep,
        bundle_id,
        all_processes,
    } = parse(arguments)?;
    let defaults = SimLogQuery::default();
    let query = SimLogQuery {
        seconds: seconds.unwrap_or(defaults.seconds),
        level: level.unwrap_or(defaults.level),
        grep,
        bundle: bundle_id,
        all_processes,
    };
    let logs = core
        .simulator_logs(caller, &device(&device_id)?, &query)
        .await
        .map_err(failed)?;
    let lines: Vec<String> = logs
        .lines
        .iter()
        .map(|l| format!("{} {} {}: {}", l.time, l.level, l.process, l.message))
        .collect();
    let mut answer =
        json!({"lines": logs.lines.len(), "log": untrusted(&from(&device_id), &lines.join("\n"))});
    if logs.dropped > 0 {
        answer["earlier_left_out"] = json!(logs.dropped);
    }
    Ok(said(&answer))
}

async fn crashes(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let Crashes { device_id, seconds } = parse(arguments)?;
    let found = core
        .simulator_crashes(caller, &device(&device_id)?, seconds.unwrap_or(3600))
        .await
        .map_err(failed)?;
    let text: Vec<String> = found
        .crashes
        .iter()
        .map(|c| {
            let mut lines = vec![format!(
                "{} {} ({})",
                c.time,
                c.app,
                c.bundle.as_deref().unwrap_or("?")
            )];
            lines.push(c.exception.clone());
            lines.extend(c.reason.clone());
            lines.extend(c.frames.iter().map(|f| format!("  {f}")));
            lines.join("\n")
        })
        .collect();
    Ok(said(&json!({
        "crashes": found.crashes.len(),
        "reports": untrusted(&from(&device_id), &text.join("\n\n")),
    })))
}

async fn profile(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let Profile {
        device_id,
        bundle_id,
        kind,
        seconds,
    } = parse(arguments)?;
    let query = SimProfileQuery {
        kind,
        seconds,
        bundle: bundle_id,
    };
    let found = core
        .simulator_profile(caller, &device(&device_id)?, &query)
        .await
        .map_err(failed)?;
    if kind == SimProfileKind::Time {
        let lines: Vec<String> = found
            .hot
            .iter()
            .map(|h| {
                format!(
                    "self {:.0} ms, total {:.0} ms  {} ({})",
                    h.self_ms, h.total_ms, h.name, h.binary
                )
            })
            .collect();
        return Ok(said(&json!({
            "sampled_ms": found.total_ms.round(),
            "functions": untrusted(&from(&device_id), &lines.join("\n")),
        })));
    }
    let text: Vec<String> = found
        .tables
        .iter()
        .map(|t| {
            let mut lines = vec![format!("{}: {} rows", t.schema, t.rows)];
            lines.extend(t.first.iter().map(|r| format!("  {r}")));
            lines.join("\n")
        })
        .collect();
    Ok(said(&json!({
        "tables": untrusted(&from(&device_id), &text.join("\n\n")),
    })))
}

async fn ui(core: &Core, caller: &ToolCaller, arguments: Value) -> Result<Vec<Value>, String> {
    let Ui {
        device_id,
        query,
        audit,
        wait_ms,
    } = parse(arguments)?;
    if query.as_ref().is_some_and(|q| q.len() > 200) {
        return Err("query is at most 200 bytes".to_owned());
    }
    if wait_ms.is_some_and(|ms| ms > MAX_WAIT_MS) {
        return Err(format!("wait_ms is at most {MAX_WAIT_MS}"));
    }
    if wait_ms.is_some() && query.as_deref().is_none_or(str::is_empty) {
        return Err("wait_ms waits for an element holding query: name one".to_owned());
    }
    let tree = core
        .simulator_ui(
            caller,
            &device(&device_id)?,
            query.as_deref(),
            audit,
            wait_ms.map(std::time::Duration::from_millis),
        )
        .await
        .map_err(failed)?;
    let quote = |t: &str| {
        if t.is_empty() {
            String::new()
        } else {
            format!(" {t:?}")
        }
    };
    let lines: Vec<String> = tree
        .elements
        .iter()
        .map(|e| {
            let el = &e.element;
            let indent = "  ".repeat(usize::from(el.depth.min(12)));
            let value = if el.value.is_empty() {
                String::new()
            } else {
                format!(" value={:?}", el.value)
            };
            let id = if el.id.is_empty() {
                String::new()
            } else {
                format!(" id={:?}", el.id)
            };
            let off = if el.enabled { "" } else { " disabled" };
            format!(
                "{indent}{}{}{value}{id} at {},{} size {}x{}{off}",
                el.kind,
                quote(&el.label),
                e.x,
                e.y,
                e.width,
                e.height
            )
        })
        .collect();
    let mut answer = json!({"elements": untrusted(&from(&device_id), &lines.join("\n"))});
    if tree.left_out > 0 {
        answer["left_out"] = json!(tree.left_out);
    }
    if let Some(findings) = tree.findings {
        let lines: Vec<String> = findings
            .iter()
            .map(|f| {
                format!(
                    "{}{} at {},{}: {}",
                    f.kind,
                    quote(&f.label),
                    f.x,
                    f.y,
                    f.problem
                )
            })
            .collect();
        answer["problems"] = if lines.is_empty() {
            json!("none found")
        } else {
            json!(untrusted(&from(&device_id), &lines.join("\n")))
        };
        if tree.findings_left_out > 0 {
            answer["problems_left_out"] = json!(tree.findings_left_out);
        }
    }
    Ok(said(&answer))
}

/// A place as "latitude,longitude", or `None` for "none".
fn place(raw: &str) -> Result<SimSetting, String> {
    let raw = raw.trim();
    if raw.eq_ignore_ascii_case("none") {
        return Ok(SimSetting::ClearLocation);
    }
    let parsed = raw
        .split_once(',')
        .and_then(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?)));
    let (latitude, longitude) =
        parsed.ok_or("location is \"latitude,longitude\" such as \"50.45,30.52\", or \"none\"")?;
    Ok(SimSetting::Location {
        latitude,
        longitude,
    })
}

async fn set(
    core: &Core,
    caller: &ToolCaller,
    name: &str,
    arguments: Value,
) -> Result<Vec<Value>, String> {
    let (device_id, settings) = match name {
        "simulator_privacy" => {
            let Privacy {
                device_id,
                action,
                service,
                bundle_id,
            } = parse(arguments)?;
            let setting = SimSetting::Privacy {
                action,
                service,
                bundle: bundle_id,
            };
            (device_id, vec![setting])
        }
        "simulator_push" => {
            let Push {
                device_id,
                bundle_id,
                payload,
            } = parse(arguments)?;
            let setting = SimSetting::Push {
                bundle: bundle_id,
                payload: payload.to_string(),
            };
            (device_id, vec![setting])
        }
        "simulator_open_url" => {
            let OpenUrl { device_id, url } = parse(arguments)?;
            (device_id, vec![SimSetting::OpenUrl { url }])
        }
        _ => {
            let Set {
                device_id,
                location,
                appearance,
                text_size,
                status_bar,
            } = parse(arguments)?;
            let mut settings = Vec::new();
            if let Some(location) = location {
                settings.push(place(&location)?);
            }
            if let Some(look) = appearance {
                settings.push(SimSetting::Appearance {
                    dark: matches!(look, Appearance::Dark),
                });
            }
            if let Some(size) = text_size {
                settings.push(SimSetting::TextSize { size });
            }
            if let Some(bar) = status_bar {
                settings.push(SimSetting::StatusBar {
                    clean: matches!(bar, StatusBar::Clean),
                });
            }
            if settings.is_empty() {
                return Err("give location, appearance, text_size or status_bar".to_owned());
            }
            (device_id, settings)
        }
    };
    let id = device(&device_id)?;
    // All checked before any is changed.
    for setting in &settings {
        setting.check().map_err(failed)?;
    }
    for setting in &settings {
        core.simulator_set(caller, &id, setting)
            .await
            .map_err(failed)?;
    }
    Ok(said(&json!({"done": true})))
}
