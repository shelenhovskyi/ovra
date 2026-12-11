//! Logs, crash reports, the accessibility tree and device settings: the
//! command lines for them and reading what comes back. Only values that
//! were checked (a UUID, a bundle id, enums, a checked URL) go on a
//! command line, each as one argument; text for a predicate is quoted.

use std::path::Path;

use ovra_services::protocol::simulator::{
    DeviceId, SimCrash, SimElement, SimLogLevel, SimLogLine, SimLogQuery, SimPrivacyAction,
    SimPrivacyService, SimSetting, SimTextSize, SimTree,
};
use serde_json::Value;

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|&a| a.to_owned()).collect()
}

/// Where an installed app's bundle is (`simctl get_app_container`).
pub(crate) fn app_container(device: &DeviceId, bundle: &str) -> Vec<String> {
    strings(&[
        "simctl",
        "get_app_container",
        device.as_str(),
        bundle,
        "app",
    ])
}

/// `text` as an NSPredicate string literal.
fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        if matches!(c, '"' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// The `log show` predicate for `query`: the app at `app` (its bundle
/// folder), else every installed app unless all processes; errors only;
/// the grep. `None` when nothing narrows it.
pub(crate) fn predicate(query: &SimLogQuery, app: Option<&str>) -> Option<String> {
    let mut parts = Vec::new();
    match app {
        Some(app) => parts.push(format!("processImagePath BEGINSWITH {}", quoted(app))),
        None if !query.all_processes => parts.push(format!(
            "processImagePath CONTAINS {}",
            quoted("/Containers/Bundle/Application/")
        )),
        None => {}
    }
    if query.level == SimLogLevel::Error {
        parts.push("(messageType == error OR messageType == fault)".to_owned());
    }
    if let Some(grep) = query.grep.as_deref().filter(|g| !g.is_empty()) {
        parts.push(format!("eventMessage CONTAINS[c] {}", quoted(grep)));
    }
    (!parts.is_empty()).then(|| parts.join(" AND "))
}

/// `log show` inside the simulator, one JSON object a line.
pub(crate) fn log_show(
    device: &DeviceId,
    query: &SimLogQuery,
    predicate: Option<String>,
) -> Vec<String> {
    let mut args = strings(&[
        "simctl",
        "spawn",
        device.as_str(),
        "log",
        "show",
        "--style",
        "ndjson",
    ]);
    args.extend(["--last".to_owned(), format!("{}s", query.seconds)]);
    match query.level {
        SimLogLevel::Info => args.push("--info".into()),
        SimLogLevel::Debug => args.extend(["--info".into(), "--debug".into()]),
        SimLogLevel::Error | SimLogLevel::Default => {}
    }
    if let Some(predicate) = predicate {
        args.extend(["--predicate".to_owned(), predicate]);
    }
    args
}

/// `log stream` inside the simulator: its installed apps' lines as they
/// are written, one JSON object a line.
pub(crate) fn log_stream(device: &DeviceId) -> Vec<String> {
    let mut args = strings(&[
        "simctl",
        "spawn",
        device.as_str(),
        "log",
        "stream",
        "--style",
        "ndjson",
        "--level",
        "default",
    ]);
    if let Some(predicate) = predicate(&SimLogQuery::default(), None) {
        args.extend(["--predicate".to_owned(), predicate]);
    }
    args
}

/// One `log show --style ndjson` line; `None` for anything else (its
/// closing summary).
pub(crate) fn log_line(line: &[u8]) -> Option<SimLogLine> {
    let value: Value = serde_json::from_slice(line).ok()?;
    let message = value["eventMessage"].as_str()?;
    let stamp = value["timestamp"].as_str().unwrap_or("");
    // "2026-12-06 18:00:01.123456+0200": the time, to milliseconds.
    let time = stamp.get(11..23).unwrap_or(stamp).to_owned();
    let process = value["processImagePath"]
        .as_str()
        .and_then(|p| p.rsplit('/').next())
        .unwrap_or("")
        .to_owned();
    Some(SimLogLine {
        time,
        level: value["messageType"]
            .as_str()
            .unwrap_or("default")
            .to_lowercase(),
        process,
        message: message.to_owned(),
    })
}

/// A crash report (`.ips`: a JSON header line, then the JSON body) of an
/// app on `device`; `None` for a report of anything else, or one that does
/// not read.
pub(crate) fn crash(id: &str, ips: &[u8], device: &DeviceId) -> Option<SimCrash> {
    let at = ips.iter().position(|&b| b == b'\n')?;
    let header: Value = serde_json::from_slice(&ips[..at]).ok()?;
    let body: Value = serde_json::from_slice(&ips[at + 1..]).ok()?;
    let proc_path = body["procPath"].as_str()?;
    let on_device = format!("/Devices/{}/", device.as_str());
    if !proc_path.contains(&on_device) || !proc_path.contains(APPS) {
        return None;
    }
    let text = |v: &Value| v.as_str().map(str::to_owned);
    let exception = {
        let kind = body["exception"]["type"].as_str().unwrap_or("crash");
        match body["exception"]["signal"].as_str() {
            Some(signal) => format!("{kind} ({signal})"),
            None => kind.to_owned(),
        }
    };
    let mut reasons: Vec<String> = Vec::new();
    reasons.extend(text(&body["exception"]["subtype"]));
    reasons.extend(text(&body["termination"]["indicator"]));
    // App specific information: a Swift fatalError's message, an
    // uncaught exception's reason.
    if let Some(asi) = body["asi"].as_object() {
        for said in asi.values().filter_map(Value::as_array).flatten() {
            reasons.extend(text(said));
        }
    }
    Some(SimCrash {
        id: id.to_owned(),
        time: text(&header["timestamp"]).unwrap_or_default(),
        app: text(&header["app_name"])
            .or_else(|| text(&body["procName"]))
            .unwrap_or_default(),
        bundle: text(&header["bundleID"]),
        exception,
        reason: (!reasons.is_empty()).then(|| reasons.join("; ")),
        frames: frames(&body),
    })
}

/// Where the simulator keeps installed apps.
const APPS: &str = "/Containers/Bundle/Application/";

/// The crashed thread's frames: the app's own, with the frame it crashed
/// in first when that is not the app's; the top ten when none is.
fn frames(body: &Value) -> Vec<String> {
    let images = body["usedImages"].as_array().cloned().unwrap_or_default();
    let faulting = body["faultingThread"].as_u64().unwrap_or(0);
    let threads = body["threads"].as_array();
    let thread = threads
        .and_then(|t| usize::try_from(faulting).ok().and_then(|i| t.get(i)))
        .or_else(|| threads.and_then(|t| t.iter().find(|t| t["triggered"] == true)));
    let Some(list) = thread.and_then(|t| t["frames"].as_array()) else {
        return Vec::new();
    };
    let image = |f: &Value| {
        f["imageIndex"]
            .as_u64()
            .and_then(|i| usize::try_from(i).ok())
            .and_then(|i| images.get(i))
    };
    let line = |f: &Value| {
        let name = image(f).and_then(|i| i["name"].as_str()).unwrap_or("?");
        match f["symbol"].as_str() {
            Some(symbol) => {
                let at = f["symbolLocation"].as_u64().unwrap_or(0);
                format!("{name} {symbol} + {at}")
            }
            None => format!("{name} +0x{:x}", f["imageOffset"].as_u64().unwrap_or(0)),
        }
    };
    let apps = |f: &Value| {
        image(f)
            .and_then(|i| i["path"].as_str())
            .is_some_and(|p| p.contains(APPS))
    };
    let own: Vec<&Value> = list.iter().filter(|f| apps(f)).collect();
    if own.is_empty() {
        return list.iter().take(10).map(line).collect();
    }
    let mut shown = Vec::new();
    if let Some(top) = list.first().filter(|f| !apps(f)) {
        shown.push(line(top));
    }
    shown.extend(own.into_iter().map(line));
    shown
}

/// The accessibility tree from `axe describe-ui`: every element with a
/// frame, parents first, and the screen's size (the first frame's).
pub(crate) fn tree(json: &[u8]) -> Option<SimTree> {
    fn walk(value: &Value, depth: u16, out: &mut Vec<SimElement>) {
        match value {
            Value::Array(items) => {
                for item in items {
                    walk(item, depth, out);
                }
            }
            Value::Object(fields) => {
                let f = &value["frame"];
                let frame = (
                    f["x"].as_f64(),
                    f["y"].as_f64(),
                    f["width"].as_f64(),
                    f["height"].as_f64(),
                );
                let mut below = depth;
                if let (Some(x), Some(y), Some(w), Some(h)) = frame {
                    let text = |k: &str| {
                        fields
                            .get(k)
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned()
                    };
                    // A password field reads as one whichever field
                    // names it, and never its value (`FILLED_PASSWORD`).
                    let secure = crate::parse::secure(value);
                    let kind = Some(text("type"))
                        .filter(|t| !t.is_empty() && !secure)
                        .or_else(|| Some(text("role")).filter(|t| !t.is_empty() && !secure))
                        .unwrap_or_else(|| {
                            if secure { "SecureTextField" } else { "Element" }.to_owned()
                        });
                    let mut shown = text("AXValue");
                    if !shown.is_empty() && (secure || ovra_services::masked_by_bullets(&shown)) {
                        ovra_services::FILLED_PASSWORD.clone_into(&mut shown);
                    }
                    out.push(SimElement {
                        kind,
                        label: text("AXLabel"),
                        value: shown,
                        id: text("AXUniqueId"),
                        frame: (x, y, w, h),
                        enabled: value["enabled"].as_bool().unwrap_or(true),
                        depth,
                    });
                    below = depth.saturating_add(1);
                }
                if let Some(children) = fields.get("children") {
                    walk(children, below, out);
                }
            }
            _ => {}
        }
    }
    let value: Value = serde_json::from_slice(json).ok()?;
    let mut elements = Vec::new();
    walk(&value, 0, &mut elements);
    let first = elements.first()?;
    let points = (first.frame.2, first.frame.3);
    Some(SimTree { points, elements })
}

/// The `simctl` command for `setting`; a push reads its payload on
/// standard input (`-`).
pub(crate) fn setting(device: &DeviceId, setting: &SimSetting) -> Vec<String> {
    let udid = device.as_str();
    match setting {
        SimSetting::Location {
            latitude,
            longitude,
        } => vec![
            "simctl".into(),
            "location".into(),
            udid.into(),
            "set".into(),
            format!("{latitude},{longitude}"),
        ],
        SimSetting::ClearLocation => strings(&["simctl", "location", udid, "clear"]),
        SimSetting::Appearance { dark } => strings(&[
            "simctl",
            "ui",
            udid,
            "appearance",
            if *dark { "dark" } else { "light" },
        ]),
        SimSetting::TextSize { size } => {
            strings(&["simctl", "ui", udid, "content_size", text_size(*size)])
        }
        SimSetting::StatusBar { clean: true } => strings(&[
            "simctl",
            "status_bar",
            udid,
            "override",
            "--time",
            "9:41",
            "--dataNetwork",
            "wifi",
            "--wifiMode",
            "active",
            "--wifiBars",
            "3",
            "--cellularMode",
            "active",
            "--cellularBars",
            "4",
            "--batteryState",
            "charged",
            "--batteryLevel",
            "100",
        ]),
        SimSetting::StatusBar { clean: false } => strings(&["simctl", "status_bar", udid, "clear"]),
        SimSetting::Privacy {
            action,
            service,
            bundle,
        } => {
            let action = match action {
                SimPrivacyAction::Grant => "grant",
                SimPrivacyAction::Revoke => "revoke",
                SimPrivacyAction::Reset => "reset",
            };
            strings(&["simctl", "privacy", udid, action, privacy(*service), bundle])
        }
        SimSetting::OpenUrl { url } => strings(&["simctl", "openurl", udid, url]),
        SimSetting::Push { bundle, .. } => strings(&["simctl", "push", udid, bundle, "-"]),
    }
}

fn text_size(size: SimTextSize) -> &'static str {
    match size {
        SimTextSize::ExtraSmall => "extra-small",
        SimTextSize::Small => "small",
        SimTextSize::Medium => "medium",
        SimTextSize::Large => "large",
        SimTextSize::ExtraLarge => "extra-large",
        SimTextSize::ExtraExtraLarge => "extra-extra-large",
        SimTextSize::ExtraExtraExtraLarge => "extra-extra-extra-large",
        SimTextSize::AccessibilityMedium => "accessibility-medium",
        SimTextSize::AccessibilityLarge => "accessibility-large",
        SimTextSize::AccessibilityExtraLarge => "accessibility-extra-large",
        SimTextSize::AccessibilityExtraExtraLarge => "accessibility-extra-extra-large",
        SimTextSize::AccessibilityExtraExtraExtraLarge => "accessibility-extra-extra-extra-large",
    }
}

fn privacy(service: SimPrivacyService) -> &'static str {
    match service {
        SimPrivacyService::All => "all",
        SimPrivacyService::Calendar => "calendar",
        SimPrivacyService::Contacts => "contacts",
        SimPrivacyService::ContactsLimited => "contacts-limited",
        SimPrivacyService::Location => "location",
        SimPrivacyService::LocationAlways => "location-always",
        SimPrivacyService::Photos => "photos",
        SimPrivacyService::PhotosAdd => "photos-add",
        SimPrivacyService::MediaLibrary => "media-library",
        SimPrivacyService::Microphone => "microphone",
        SimPrivacyService::Motion => "motion",
        SimPrivacyService::Reminders => "reminders",
        SimPrivacyService::Siri => "siri",
    }
}

/// A simulator's own data folder: apps, their data and sign-ins.
pub(crate) fn device_data(home: &Path, device: &DeviceId) -> std::path::PathBuf {
    home.join("Library/Developer/CoreSimulator/Devices")
        .join(device.as_str())
        .join("data")
}

/// The person's crash reports folder.
pub(crate) fn reports_dir(home: &Path) -> std::path::PathBuf {
    home.join("Library/Logs/DiagnosticReports")
}
