//! Reading what `simctl` and AXe print.

use ovra_services::protocol::simulator::{DeviceId, SimDevice};
use serde_json::Value;

/// iPhone and iPad simulators from `simctl list devices available --json`:
/// running ones first, then the newest system, then by name.
pub(crate) fn devices(json: &[u8]) -> Vec<SimDevice> {
    let Ok(value) = serde_json::from_slice::<Value>(json) else {
        return Vec::new();
    };
    let Some(runtimes) = value["devices"].as_object() else {
        return Vec::new();
    };
    let mut found: Vec<(Vec<u32>, SimDevice)> = Vec::new();
    for (key, list) in runtimes {
        let Some((runtime, version)) = runtime_name(key) else {
            continue;
        };
        for device in list.as_array().into_iter().flatten() {
            let Some(id) = device["udid"]
                .as_str()
                .and_then(|u| DeviceId::parse(u).ok())
            else {
                continue;
            };
            if device["isAvailable"] == Value::Bool(false) {
                continue;
            }
            let name = device["name"].as_str().unwrap_or("Simulator").to_owned();
            let booted = device["state"] == "Booted";
            found.push((
                version.clone(),
                SimDevice {
                    id,
                    name,
                    runtime: runtime.clone(),
                    booted,
                },
            ));
        }
    }
    found.sort_by(|(va, a), (vb, b)| {
        b.booted
            .cmp(&a.booted)
            .then(vb.cmp(va))
            .then(a.name.cmp(&b.name))
    });
    found.into_iter().map(|(_, d)| d).collect()
}

/// "com.apple.CoreSimulator.SimRuntime.iOS-18-2" is ("iOS 18.2", [18, 2]);
/// other systems (watchOS, tvOS, visionOS) are left out.
fn runtime_name(key: &str) -> Option<(String, Vec<u32>)> {
    let rest = key.rsplit('.').next()?.strip_prefix("iOS-")?;
    let version: Vec<u32> = rest
        .split('-')
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let shown: Vec<String> = version.iter().map(u32::to_string).collect();
    Some((format!("iOS {}", shown.join(".")), version))
}

/// A PNG's width and height in pixels, from its header.
pub(crate) fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    if png.get(..8)? != b"\x89PNG\r\n\x1a\n" || png.get(12..16)? != b"IHDR" {
        return None;
    }
    let word = |at: usize| png.get(at..at + 4)?.try_into().ok().map(u32::from_be_bytes);
    Some((word(16)?, word(20)?))
}

/// The screen in points from `axe describe-ui`: the first element with a
/// frame is the application, as big as the screen.
pub(crate) fn points(json: &[u8]) -> Option<(f64, f64)> {
    fn first(value: &Value) -> Option<(f64, f64)> {
        if let Some(frame) = value.get("frame") {
            let (w, h) = (frame["width"].as_f64()?, frame["height"].as_f64()?);
            if w > 0.0 && h > 0.0 {
                return Some((w, h));
            }
        }
        match value {
            Value::Array(items) => items.iter().find_map(first),
            Value::Object(fields) => fields.values().find_map(first),
            _ => None,
        }
    }
    first(&serde_json::from_slice(json).ok()?)
}

/// Whether `axe describe-ui --point` found a password (secure text) field:
/// the element itself, not one inside it, as AXe names it in any of its
/// fields for the kind.
pub(crate) fn password_field(json: &[u8]) -> bool {
    let Ok(value) = serde_json::from_slice::<Value>(json) else {
        return false;
    };
    let element = match &value {
        Value::Array(items) => items.first(),
        Value::Object(_) => Some(&value),
        _ => None,
    };
    element.is_some_and(secure)
}

/// Whether an element AXe describes is a password (secure text) field, as
/// it names that in any of its fields for the kind.
pub(crate) fn secure(element: &Value) -> bool {
    let says = |field: &str, what: &str| {
        element[field]
            .as_str()
            .is_some_and(|v| v.eq_ignore_ascii_case(what))
    };
    says("type", "SecureTextField")
        || says("subrole", "AXSecureTextField")
        || says("role_description", "secure text field")
}

/// `du -sk`'s first number, in bytes.
pub(crate) fn du_bytes(out: &str) -> Option<u64> {
    let kib: u64 = out.split_whitespace().next()?.parse().ok()?;
    kib.checked_mul(1024)
}
