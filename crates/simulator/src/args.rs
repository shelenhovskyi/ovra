//! The command lines, built from checked values only.

use std::path::Path;

use ovra_services::protocol::simulator::{DeviceId, SCREEN_SPAN, SimInput, SimKey};

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|&a| a.to_owned()).collect()
}

pub(crate) fn list() -> Vec<String> {
    strings(&["simctl", "list", "devices", "available", "--json"])
}

/// Finds Xcode's MCP bridge, without running it.
pub(crate) fn find_bridge() -> Vec<String> {
    strings(&["--find", "mcpbridge"])
}

pub(crate) fn boot(device: &DeviceId) -> Vec<String> {
    strings(&["simctl", "bootstatus", device.as_str(), "-b"])
}

/// `app` is a checked absolute path of a `.app` folder.
pub(crate) fn install(device: &DeviceId, app: &Path) -> Vec<String> {
    vec![
        "simctl".into(),
        "install".into(),
        device.as_str().into(),
        app.to_string_lossy().into_owned(),
    ]
}

/// `--terminate-running-process` starts the new build, not the old one;
/// `bundle` is a checked bundle id, so it cannot read as an option.
pub(crate) fn launch(device: &DeviceId, bundle: &str) -> Vec<String> {
    strings(&[
        "simctl",
        "launch",
        "--terminate-running-process",
        device.as_str(),
        bundle,
    ])
}

pub(crate) fn shutdown(device: &DeviceId) -> Vec<String> {
    strings(&["simctl", "shutdown", device.as_str()])
}

pub(crate) fn erase(device: &DeviceId) -> Vec<String> {
    strings(&["simctl", "erase", device.as_str()])
}

/// simctl writes the screenshot to a file: `-` is no stdout to it but a
/// file named `-`, which fails in a launched app's read-only `/`.
pub(crate) fn screenshot(device: &DeviceId, to: &Path) -> Vec<String> {
    vec![
        "simctl".into(),
        "io".into(),
        device.as_str().into(),
        "screenshot".into(),
        "--type=png".into(),
        to.to_string_lossy().into_owned(),
    ]
}

/// AXe's screenshot, as a PNG file at `to`.
pub(crate) fn axe_screenshot(device: &DeviceId, to: &Path) -> Vec<String> {
    vec![
        "screenshot".into(),
        "--output".into(),
        to.to_string_lossy().into_owned(),
        "--udid".into(),
        device.as_str().into(),
    ]
}

/// Opens `app` (Simulator.app) on `device`'s window.
pub(crate) fn window(app: &Path, device: &DeviceId) -> Vec<String> {
    vec![
        "-a".into(),
        app.to_string_lossy().into_owned(),
        "--args".into(),
        "-CurrentDeviceUDID".into(),
        device.as_str().into(),
    ]
}

pub(crate) fn describe(device: &DeviceId) -> Vec<String> {
    strings(&["describe-ui", "--udid", device.as_str()])
}

/// The element at `point` (ten-thousandths of the screen, `size` in points).
pub(crate) fn describe_at(device: &DeviceId, point: (u16, u16), size: (f64, f64)) -> Vec<String> {
    let at = format!("{},{}", at(point.0, size.0), at(point.1, size.1));
    vec![
        "describe-ui".into(),
        "--point".into(),
        at,
        "--udid".into(),
        device.as_str().into(),
    ]
}

/// Types what AXe reads on standard input: a password never goes on a
/// command line, where other programs of the Mac could read it.
pub(crate) fn type_stdin(device: &DeviceId) -> Vec<String> {
    strings(&["type", "--stdin", "--udid", device.as_str()])
}

/// A finger held on the screen through AXe's selected input: `down`
/// without `token` puts one there (AXe answers its token), with `token`
/// moves it; `up` lifts it. `screen` is the active screen's id and UUID.
pub(crate) fn touch(
    device: &DeviceId,
    up: bool,
    point: (u16, u16),
    size: (f64, f64),
    token: Option<&str>,
    screen: Option<&(u64, String)>,
) -> Vec<String> {
    let mut args = vec![
        "touch".into(),
        "-x".into(),
        at(point.0, size.0),
        "-y".into(),
        at(point.1, size.1),
        if up { "--up" } else { "--down" }.into(),
    ];
    if let Some(token) = token {
        args.extend(["--contact-token".into(), token.into()]);
    }
    args.extend(["--input-mode".into(), "selected".into()]);
    if let Some((id, uuid)) = screen {
        args.extend([
            "--screen-id".into(),
            id.to_string(),
            "--screen-uuid".into(),
            uuid.clone(),
        ]);
    }
    args.extend(["--udid".into(), device.as_str().into()]);
    args
}

pub(crate) fn displays(device: &DeviceId) -> Vec<String> {
    strings(&["displays", "--udid", device.as_str()])
}

/// A position in ten-thousandths of `span` points, to one decimal.
fn at(value: u16, span: f64) -> String {
    let points = f64::from(value) / f64::from(SCREEN_SPAN) * span;
    format!("{:.1}", (points * 10.0).round() / 10.0)
}

/// The AXe command for `input`; `size` is the screen in points (used by
/// taps and swipes). Text goes after `--`, so a leading `-` stays text.
pub(crate) fn input(device: &DeviceId, input: &SimInput, size: (f64, f64)) -> Vec<String> {
    let (w, h) = size;
    let udid = ["--udid".to_owned(), device.as_str().to_owned()];
    let mut args: Vec<String> = match input {
        SimInput::Tap { x, y } => {
            vec!["tap".into(), "-x".into(), at(*x, w), "-y".into(), at(*y, h)]
        }
        SimInput::Swipe {
            from_x,
            from_y,
            to_x,
            to_y,
        } => vec![
            "swipe".into(),
            "--start-x".into(),
            at(*from_x, w),
            "--start-y".into(),
            at(*from_y, h),
            "--end-x".into(),
            at(*to_x, w),
            "--end-y".into(),
            at(*to_y, h),
        ],
        SimInput::Home => vec!["button".into(), "home".into()],
        // Never reached: `XcodeSimulators::input` sends every touch through
        // `touch::Touches` with its token. Here only so the match is whole.
        SimInput::Touch { x, y, .. } => vec![
            "touch".into(),
            "-x".into(),
            at(*x, w),
            "-y".into(),
            at(*y, h),
            "--down".into(),
            "--up".into(),
        ],
        // Command (227) + A (4).
        SimInput::Key {
            key: SimKey::SelectAll,
            ..
        } => strings(&["key-combo", "--modifiers", "227", "--key", "4"]),
        SimInput::Key { key, times } => {
            let code = hid(*key).to_string();
            let codes = vec![code; usize::from(*times)].join(",");
            vec!["key-sequence".into(), "--keycodes".into(), codes]
        }
        SimInput::Text { text } => {
            let mut args = vec!["type".into()];
            args.extend(udid.clone());
            args.extend(["--".into(), text.clone()]);
            return args;
        }
    };
    args.extend(udid);
    args
}

/// The USB HID usage of a key. Select all is sent as Command + A by
/// `input`, so its arm (A) is here only to keep the match whole.
fn hid(key: SimKey) -> u8 {
    match key {
        SimKey::Return => 40,
        SimKey::Escape => 41,
        SimKey::Backspace => 42,
        SimKey::Tab => 43,
        SimKey::Delete => 76,
        SimKey::Right => 79,
        SimKey::Left => 80,
        SimKey::Down => 81,
        SimKey::Up => 82,
        SimKey::SelectAll => 4,
    }
}
