//! `simulator.*`: the iOS Simulator in the side panel (ADR 0023,
//! `docs/specs/simulator.md`). Agents reach simulators through their own
//! IDE tools (`Core::simulator_*`), not through these requests.

use serde::{Deserialize, Serialize};

use super::agents::SessionId;
use super::projects::ProjectId;
use super::{ErrorCode, ProtocolError};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum SimulatorRequest {
    /// What this computer has, and whether `project` looks like a mobile
    /// app. Answers `simulator.status`.
    #[serde(rename = "simulator.status")]
    Status {
        #[serde(default)]
        project: Option<ProjectId>,
    },
    /// Starts a simulator without a window; one running already is fine.
    /// With `project`, that project's agents may use it from then on.
    /// Answers `ok`.
    #[serde(rename = "simulator.boot")]
    Boot {
        device: DeviceId,
        #[serde(default)]
        project: Option<ProjectId>,
    },
    /// Shuts a simulator down. Answers `ok`.
    #[serde(rename = "simulator.shutdown")]
    Shutdown { device: DeviceId },
    /// Installs AXe (taps and typing) with the person's Homebrew and
    /// answers `ok` once it works, or an error saying why not.
    #[serde(rename = "simulator.install_axe")]
    InstallAxe {},
    /// The running simulator's latest frame for the Simulator tab: one
    /// newer than `after` (a frame's `seq`) as soon as it comes, else, after
    /// a short wait, the latest again. Frames flow only while asked for.
    /// Answers `simulator.frame`.
    #[serde(rename = "simulator.frame")]
    Frame {
        device: DeviceId,
        #[serde(default)]
        after: u64,
    },
    /// Shows the running simulator in Xcode's Simulator window too, for
    /// what is easier there (signing in, the keyboard). Answers `ok`.
    #[serde(rename = "simulator.window")]
    Window { device: DeviceId },
    /// A tap, swipe, text or button press. Answers `ok`.
    #[serde(rename = "simulator.input")]
    Input { device: DeviceId, input: SimInput },
    /// Gives the project's agents Xcode's own tools (its MCP server,
    /// `xcrun mcpbridge`, Xcode 26.3 or later): on adds `xcode` to the
    /// project's `.mcp.json` when it has none and turns it on for Ovra
    /// (`catalog.set_server`); off turns it off and leaves the file.
    /// Answers `ok`.
    #[serde(rename = "simulator.use_xcode_tools")]
    UseXcodeTools { project: ProjectId, on: bool },
    /// Crash reports of the simulator's apps from the last `seconds`.
    /// Answers `simulator.crashes`.
    #[serde(rename = "simulator.crashes")]
    Crashes {
        device: DeviceId,
        #[serde(default = "crash_window")]
        seconds: u32,
    },
    /// The copies of apps' data Ovra made on `device` before agents drove
    /// them, newest first. Answers `simulator.saved`.
    #[serde(rename = "simulator.saved")]
    Saved { device: DeviceId },
    /// Puts the copy `id` of the app `bundle`'s data back on `device`,
    /// keeping what it replaces as a copy too, so this is undone the same
    /// way. Answers `ok`.
    #[serde(rename = "simulator.restore")]
    Restore {
        device: DeviceId,
        bundle: String,
        id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum SimulatorResponse {
    #[serde(rename = "simulator.status")]
    Status(SimulatorStatus),
    #[serde(rename = "simulator.frame")]
    Frame(SimFrame),
    #[serde(rename = "simulator.crashes")]
    Crashes(SimCrashes),
    #[serde(rename = "simulator.saved")]
    Saved(SimSaved),
}

/// Copies of apps' data on one simulator, newest first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimSaved {
    pub copies: Vec<SavedAppData>,
}

/// One copy of an app's data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedAppData {
    pub id: String,
    pub bundle: String,
    /// When it was made, in milliseconds since 1970.
    pub taken_ms: u64,
    /// Made just before a restore, of what the restore replaced; else
    /// before an agent's first launch of the app in its run.
    pub before_restore: bool,
}

/// A simulator's UDID, as `simctl` prints it; only that shape is taken, so
/// it can go on a command line as one argument.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct DeviceId(String);

impl DeviceId {
    pub fn parse(raw: &str) -> Result<Self, ProtocolError> {
        let groups: Vec<&str> = raw.split('-').collect();
        let sizes = [8, 4, 4, 4, 12];
        let ok = groups.len() == sizes.len()
            && groups
                .iter()
                .zip(sizes)
                .all(|(g, n)| g.len() == n && g.bytes().all(|b| b.is_ascii_hexdigit()));
        if ok {
            Ok(Self(raw.to_ascii_uppercase()))
        } else {
            Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "a simulator id is a UUID",
            ))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for DeviceId {
    type Error = ProtocolError;
    fn try_from(raw: String) -> Result<Self, Self::Error> {
        Self::parse(&raw)
    }
}

impl From<DeviceId> for String {
    fn from(id: DeviceId) -> Self {
        id.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimDevice {
    pub id: DeviceId,
    /// "iPhone 16 Pro".
    pub name: String,
    /// "iOS 18.2".
    pub runtime: String,
    pub booted: bool,
}

/// What the service found on this computer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimFound {
    /// `xcrun simctl` works: a Mac with Xcode's iOS platform.
    pub available: bool,
    /// AXe is installed, so the screen takes taps and typing.
    pub touch: bool,
    pub devices: Vec<SimDevice>,
    /// Xcode has its MCP server for agents (`xcrun mcpbridge`).
    #[serde(default)]
    pub xcode_tools: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimulatorStatus {
    #[serde(flatten)]
    pub found: SimFound,
    /// The project looks like a mobile app.
    pub mobile: bool,
    /// The simulators the project's agents may use.
    #[serde(default)]
    pub shared: Vec<DeviceId>,
    /// The project's agents get Xcode's tools (`simulator.use_xcode_tools`).
    #[serde(default)]
    pub xcode_tools_on: bool,
    /// The running simulators the project's Simulator tab or its sessions
    /// used, the latest first: the tab shows the open task's own.
    #[serde(default)]
    pub uses: Vec<SimUse>,
    /// Running simulators another project holds: the tab shows one only
    /// when nothing else runs, and says whose.
    #[serde(default)]
    pub elsewhere: Vec<SimHeld>,
}

/// A simulator a project's session (or, with none, its Simulator tab)
/// used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimUse {
    pub device: DeviceId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionId>,
}

/// A running simulator another project holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimHeld {
    pub device: DeviceId,
    pub project: ProjectId,
}

/// A screenshot: `png` is base64, `width` and `height` are pixels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimScreen {
    pub png: String,
    pub width: u32,
    pub height: u32,
}

/// A frame of a running simulator's screen: `image` is base64 of `mime`,
/// `width` and `height` are pixels. `seq` counts the frames of a stream;
/// 0 means there is no stream and the frame is a screenshot, so the tab
/// asks again after a pause.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimFrame {
    pub image: String,
    pub mime: SimImage,
    pub width: u32,
    pub height: u32,
    pub seq: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SimImage {
    #[serde(rename = "image/png")]
    Png,
    #[serde(rename = "image/jpeg")]
    Jpeg,
}

impl From<SimScreen> for SimFrame {
    fn from(screen: SimScreen) -> Self {
        Self {
            image: screen.png,
            mime: SimImage::Png,
            width: screen.width,
            height: screen.height,
            seq: 0,
        }
    }
}

/// The most a position can be: positions are ten-thousandths of the
/// screen's width and height.
pub const SCREEN_SPAN: u16 = 10_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SimInput {
    Tap {
        x: u16,
        y: u16,
    },
    Swipe {
        from_x: u16,
        from_y: u16,
        to_x: u16,
        to_y: u16,
    },
    Text {
        text: String,
    },
    /// A key of the hardware keyboard, pressed `times` times (1 to
    /// [`MAX_PRESSES`]).
    Key {
        key: SimKey,
        #[serde(default = "one")]
        times: u8,
    },
    Home,
    /// One step of a finger the person holds on the screen: `down` puts it
    /// there, `move` drags it (the screen follows at once), `up` lifts it.
    Touch {
        phase: TouchPhase,
        x: u16,
        y: u16,
    },
}

/// Where a held finger is in its touch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TouchPhase {
    Down,
    Move,
    Up,
}

/// The most presses of one key in one input.
pub const MAX_PRESSES: u8 = 50;

fn one() -> u8 {
    1
}

/// The keys an input may press: editing and moving around a form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimKey {
    Return,
    Backspace,
    Delete,
    Tab,
    Escape,
    Left,
    Right,
    Up,
    Down,
    /// Command+A.
    SelectAll,
}

impl SimInput {
    /// Refuses positions off the screen and empty or overlong text.
    pub fn check(&self) -> Result<(), ProtocolError> {
        let on = |v: &u16| *v <= SCREEN_SPAN;
        let ok = match self {
            Self::Tap { x, y } | Self::Touch { x, y, .. } => on(x) && on(y),
            Self::Swipe {
                from_x,
                from_y,
                to_x,
                to_y,
            } => [from_x, from_y, to_x, to_y].into_iter().all(on),
            Self::Text { text } => !text.is_empty() && text.len() <= 1000,
            Self::Key { times, .. } => (1..=MAX_PRESSES).contains(times),
            Self::Home => true,
        };
        if ok {
            Ok(())
        } else {
            Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "the input is off the screen, its text is empty or too long, or its key is pressed 0 or over 50 times",
            ))
        }
    }
}

/// The most seconds logs and crashes look back: a week.
pub const MAX_LOOK_BACK: u32 = 7 * 24 * 3600;

fn crash_window() -> u32 {
    3600
}

fn log_window() -> u32 {
    300
}

/// Which log lines to read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimLogQuery {
    /// How far back, 1 to [`MAX_LOOK_BACK`].
    #[serde(default = "log_window")]
    pub seconds: u32,
    #[serde(default)]
    pub level: SimLogLevel,
    /// Only lines whose message holds this, case ignored; at most 200 bytes.
    #[serde(default)]
    pub grep: Option<String>,
    /// Only this app's lines (its bundle id); else every installed app's.
    #[serde(default)]
    pub bundle: Option<String>,
    /// Every process of the simulator, the system's too.
    #[serde(default)]
    pub all_processes: bool,
}

impl Default for SimLogQuery {
    fn default() -> Self {
        Self {
            seconds: log_window(),
            level: SimLogLevel::default(),
            grep: None,
            bundle: None,
            all_processes: false,
        }
    }
}

impl SimLogQuery {
    /// Refuses a look back of 0 or over a week and an overlong `grep`.
    pub fn check(&self) -> Result<(), ProtocolError> {
        let ok = (1..=MAX_LOOK_BACK).contains(&self.seconds)
            && self.grep.as_ref().is_none_or(|g| g.len() <= 200);
        if ok {
            Ok(())
        } else {
            Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "seconds is 1 to 604800 and grep at most 200 bytes",
            ))
        }
    }
}

/// The least level a log line has to have.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimLogLevel {
    /// Errors and faults only.
    Error,
    /// What `log show` shows by default: default, error and fault.
    #[default]
    Default,
    Info,
    Debug,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimLogs {
    /// Oldest first; only the latest when there were more.
    pub lines: Vec<SimLogLine>,
    /// Lines left out at the start.
    #[serde(default)]
    pub dropped: u32,
}

/// One log line. Everything but `time` and `level` is the app's: data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimLogLine {
    /// "18:00:01.123", the Mac's local time.
    pub time: String,
    /// "error", "fault", "default", "info" or "debug".
    pub level: String,
    /// The process's name.
    pub process: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimCrashes {
    /// Newest first.
    pub crashes: Vec<SimCrash>,
}

/// One crash report of an app on the simulator, cut down. All text but
/// `id` is from the app or its report: data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimCrash {
    /// The report's file name.
    pub id: String,
    /// When it crashed, as the report says ("2026-12-06 18:00:01.00 +0000").
    pub time: String,
    pub app: String,
    #[serde(default)]
    pub bundle: Option<String>,
    /// "EXC_BAD_ACCESS (SIGSEGV)".
    pub exception: String,
    #[serde(default)]
    pub reason: Option<String>,
    /// The crashed thread's frames, the app's own first-class: "App
    /// ContentView.body.getter + 120".
    pub frames: Vec<String>,
}

// Below, like `SimLogQuery`, `SimLogs` and `SimLogLine` above: what the
// `Simulators` service and the agent tools pass, not sent to the UI (no
// TypeScript twin).

/// One element of the screen's accessibility tree, with its frame in
/// points. Text fields are the app's: data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimElement {
    /// "Button", "StaticText", "TextField".
    pub kind: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub value: String,
    /// The accessibility identifier.
    #[serde(default)]
    pub id: String,
    /// x, y, width, height in points.
    pub frame: (f64, f64, f64, f64),
    pub enabled: bool,
    /// How deep in the tree, 0 at the top.
    pub depth: u16,
}

/// The screen's accessibility tree: the screen's size in points and its
/// elements, parents before children.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SimTree {
    pub points: (f64, f64),
    pub elements: Vec<SimElement>,
}

/// A setting of the device, changed through `simctl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SimSetting {
    Location {
        latitude: f64,
        longitude: f64,
    },
    ClearLocation,
    Appearance {
        dark: bool,
    },
    TextSize {
        size: SimTextSize,
    },
    /// A clean status bar for screenshots (9:41, full bars and battery), or
    /// the real one back.
    StatusBar {
        clean: bool,
    },
    Privacy {
        action: SimPrivacyAction,
        service: SimPrivacyService,
        bundle: String,
    },
    OpenUrl {
        url: String,
    },
    /// `payload` is a JSON object, at most 4096 bytes.
    Push {
        bundle: String,
        payload: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimTextSize {
    ExtraSmall,
    Small,
    Medium,
    Large,
    ExtraLarge,
    ExtraExtraLarge,
    ExtraExtraExtraLarge,
    AccessibilityMedium,
    AccessibilityLarge,
    AccessibilityExtraLarge,
    AccessibilityExtraExtraLarge,
    AccessibilityExtraExtraExtraLarge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimPrivacyAction {
    Grant,
    Revoke,
    Reset,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimPrivacyService {
    All,
    Calendar,
    Contacts,
    ContactsLimited,
    Location,
    LocationAlways,
    Photos,
    PhotosAdd,
    MediaLibrary,
    Microphone,
    Motion,
    Reminders,
    Siri,
}

/// A bundle id as Info.plist has it: 1 to 255 letters, digits, dots and
/// dashes, starting with a letter or digit, so it never reads as an option.
pub fn bundle_id(id: &str) -> bool {
    id.len() <= 255
        && id.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

impl SimSetting {
    /// Refuses a place off the globe, a bad bundle id, a URL that could
    /// read as an option or open a file, and a payload that is not a small
    /// JSON object.
    pub fn check(&self) -> Result<(), ProtocolError> {
        let bad = |why: &str| Err(ProtocolError::new(ErrorCode::BadRequest, why.to_owned()));
        match self {
            Self::Location {
                latitude,
                longitude,
            } => {
                if !((-90.0..=90.0).contains(latitude) && (-180.0..=180.0).contains(longitude)) {
                    return bad("latitude is -90 to 90 and longitude -180 to 180");
                }
            }
            Self::Privacy { bundle, .. } | Self::Push { bundle, .. } if !bundle_id(bundle) => {
                return bad(
                    "a bundle id is letters, digits, dots and dashes, such as com.example.app",
                );
            }
            Self::OpenUrl { url } if !open_url(url) => {
                return bad(
                    "give a URL with a scheme, such as https://example.com or myapp://item/1, at most 2048 bytes; not file:",
                );
            }
            Self::Push { payload, .. } => {
                let object =
                    serde_json::from_str::<serde_json::Value>(payload).is_ok_and(|v| v.is_object());
                if payload.len() > 4096 || !object {
                    return bad(
                        "the payload is a JSON object of at most 4096 bytes, such as {\"aps\":{\"alert\":\"Hi\"}}",
                    );
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// A URL `simctl openurl` may take: a scheme first (so never an option),
/// no spaces or control characters, not a file.
fn open_url(url: &str) -> bool {
    let Some((scheme, _)) = url.split_once(':') else {
        return false;
    };
    url.len() <= 2048
        && scheme
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
        && !scheme.eq_ignore_ascii_case("file")
        && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// The longest recording `simulator_profile` makes, in seconds.
pub const MAX_PROFILE: u32 = 60;

/// What Instruments records of a running app (item 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimProfileKind {
    /// Time Profiler: where the app spends its time.
    Time,
    Allocations,
    Leaks,
    /// Animation Hitches: frames shown late.
    Hitches,
}

impl SimProfileKind {
    /// The Instruments template that records it.
    pub fn template(self) -> &'static str {
        match self {
            Self::Time => "Time Profiler",
            Self::Allocations => "Allocations",
            Self::Leaks => "Leaks",
            Self::Hitches => "Animation Hitches",
        }
    }
}

/// A recording of the running app `bundle`, `seconds` long.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimProfileQuery {
    pub kind: SimProfileKind,
    pub seconds: u32,
    pub bundle: String,
}

impl SimProfileQuery {
    pub fn check(&self) -> Result<(), ProtocolError> {
        if !(1..=MAX_PROFILE).contains(&self.seconds) {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "seconds is 1 to 60",
            ));
        }
        if !bundle_id(&self.bundle) {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "a bundle id is letters, digits, dots and dashes, such as com.example.app",
            ));
        }
        Ok(())
    }
}

/// What a recording found. Names and cells are the app's: data.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SimProfile {
    /// Time: the functions the app spent most time in, heaviest first.
    pub hot: Vec<SimHotFunction>,
    /// Time: the samples' whole weight, in milliseconds.
    pub total_ms: f64,
    /// The other kinds: each table the recording holds.
    pub tables: Vec<SimTable>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimHotFunction {
    pub name: String,
    /// The binary it is in, such as the app's own or UIKitCore.
    pub binary: String,
    /// Time in the function itself, and with what it called.
    pub self_ms: f64,
    pub total_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimTable {
    /// Instruments' schema name, such as "leaks".
    pub schema: String,
    pub rows: u64,
    /// The first rows, each as "column: value" pairs.
    pub first: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Request, Response};

    const ID: &str = "0F1E2D3C-4B5A-6978-8796-A5B4C3D2E1F0";

    #[test]
    fn wire_format_is_stable() {
        let device = || DeviceId::parse(ID).unwrap_or_else(|e| panic!("{e}"));
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::Simulator(SimulatorRequest::Status { project: Some(ProjectId("p".into())) }),
                Request::Simulator(SimulatorRequest::Boot { device: device(), project: Some(ProjectId("p".into())) }),
                Request::Simulator(SimulatorRequest::Shutdown { device: device() }),
                Request::Simulator(SimulatorRequest::Window { device: device() }),
                Request::Simulator(SimulatorRequest::InstallAxe {}),
                Request::Simulator(SimulatorRequest::Input { device: device(), input: SimInput::Tap { x: 5000, y: 10_000 } }),
                Request::Simulator(SimulatorRequest::Input { device: device(), input: SimInput::Swipe { from_x: 1, from_y: 2, to_x: 3, to_y: 4 } }),
                Request::Simulator(SimulatorRequest::Input { device: device(), input: SimInput::Text { text: "hi".into() } }),
                Request::Simulator(SimulatorRequest::Input { device: device(), input: SimInput::Key { key: SimKey::SelectAll, times: 1 } }),
                Request::Simulator(SimulatorRequest::Input { device: device(), input: SimInput::Home }),
                Request::Simulator(SimulatorRequest::Crashes { device: device(), seconds: 3600 }),
                Request::Simulator(SimulatorRequest::UseXcodeTools { project: ProjectId("p".into()), on: true }),
                Request::Simulator(SimulatorRequest::Input { device: device(), input: SimInput::Touch { phase: TouchPhase::Move, x: 1, y: 2 } }),
                Request::Simulator(SimulatorRequest::Frame { device: device(), after: 7 }),
            ],
            "responses": [
                Response::Simulator(SimulatorResponse::Status(SimulatorStatus {
                    found: SimFound {
                        available: true,
                        touch: false,
                        devices: vec![SimDevice { id: device(), name: "iPhone 16".into(), runtime: "iOS 18.2".into(), booted: true }],
                        xcode_tools: true,
                    },
                    mobile: true, shared: vec![device()], xcode_tools_on: false,
                    uses: vec![SimUse { device: device(), session: Some(SessionId("s".into())) }, SimUse { device: device(), session: None }],
                    elsewhere: vec![SimHeld { device: device(), project: ProjectId("q".into()) }],
                })),
                Response::Simulator(SimulatorResponse::Frame(SimFrame { image: "/9j/".into(), mime: SimImage::Jpeg, width: 1179, height: 2556, seq: 8 })),
                Response::Simulator(SimulatorResponse::Crashes(SimCrashes { crashes: vec![SimCrash { id: "App-2026-12-06-180001.ips".into(), time: "2026-12-06 18:00:01.00 +0000".into(), app: "App".into(), bundle: Some("com.example.app".into()), exception: "EXC_BREAKPOINT (SIGTRAP)".into(), reason: None, frames: vec!["App ContentView.body.getter + 120".into()] }] })),
            ],
        }));
    }

    #[test]
    fn logs_query_defaults_and_limits() {
        let query: SimLogQuery = serde_json::from_str("{}").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(query, SimLogQuery::default());
        assert_eq!((query.seconds, query.level), (300, SimLogLevel::Default));
        assert!(query.check().is_ok());
        let wide = SimLogQuery {
            seconds: MAX_LOOK_BACK + 1,
            ..SimLogQuery::default()
        };
        assert!(wide.check().is_err());
        let zero = SimLogQuery {
            seconds: 0,
            ..SimLogQuery::default()
        };
        assert!(zero.check().is_err());
        let long = SimLogQuery {
            grep: Some("a".repeat(201)),
            ..SimLogQuery::default()
        };
        assert!(long.check().is_err());
    }

    #[test]
    fn profiles_are_short_and_of_one_app() {
        let query = |seconds, bundle: &str| SimProfileQuery {
            kind: SimProfileKind::Time,
            seconds,
            bundle: bundle.into(),
        };
        assert!(query(60, "com.example.app").check().is_ok());
        assert!(query(0, "com.example.app").check().is_err());
        assert!(query(61, "com.example.app").check().is_err());
        assert!(query(5, "--all-processes").check().is_err());
        assert_eq!(SimProfileKind::Hitches.template(), "Animation Hitches");
    }

    #[test]
    fn settings_refuse_what_could_escape() {
        let url = |u: &str| SimSetting::OpenUrl { url: u.into() }.check().is_ok();
        assert!(url("https://example.com/a?b=c") && url("myapp://item/1") && url("tel:123"));
        for bad in [
            "-a",
            "file:///etc/passwd",
            "FILE:/x",
            "no scheme",
            "1http://x",
            "https://a b",
            "x:\u{7}",
        ] {
            assert!(!url(bad), "{bad}");
        }
        let at = |latitude, longitude| {
            SimSetting::Location {
                latitude,
                longitude,
            }
            .check()
            .is_ok()
        };
        assert!(at(50.45, 30.52) && !at(91.0, 0.0) && !at(0.0, -181.0) && !at(f64::NAN, 0.0));
        let push = |bundle: &str, payload: &str| {
            SimSetting::Push {
                bundle: bundle.into(),
                payload: payload.into(),
            }
            .check()
            .is_ok()
        };
        assert!(push("com.example.app", r#"{"aps":{"alert":"Hi"}}"#));
        assert!(!push("-com", "{}") && !push("com.example.app", "[1]"));
        assert!(!push(
            "com.example.app",
            &format!("{{\"a\":\"{}\"}}", "x".repeat(4096))
        ));
        let privacy = |bundle: &str| {
            SimSetting::Privacy {
                action: SimPrivacyAction::Grant,
                service: SimPrivacyService::Photos,
                bundle: bundle.into(),
            }
            .check()
            .is_ok()
        };
        assert!(privacy("com.example.app") && !privacy("--all"));
    }

    #[test]
    fn device_ids_are_uuids() {
        assert_eq!(
            DeviceId::parse(&ID.to_lowercase()).map(String::from),
            Ok(ID.to_owned())
        );
        for bad in [
            "",
            "booted",
            "--udid",
            "0F1E2D3C-4B5A-6978-8796-A5B4C3D2E1F",
            "0F1E2D3C-4B5A-6978-8796-A5B4C3D2E1FG",
            "0F1E2D3C4B5A-6978-8796-A5B4C3D2E1F0-",
        ] {
            assert!(DeviceId::parse(bad).is_err(), "{bad}");
        }
        let wire: Result<DeviceId, _> = serde_json::from_str("\"-rf\"");
        assert!(wire.is_err());
    }

    #[test]
    fn input_stays_on_the_screen() {
        assert!(SimInput::Tap { x: 10_000, y: 0 }.check().is_ok());
        assert!(SimInput::Tap { x: 10_001, y: 0 }.check().is_err());
        assert!(
            SimInput::Swipe {
                from_x: 0,
                from_y: 0,
                to_x: 0,
                to_y: 10_001
            }
            .check()
            .is_err()
        );
        assert!(
            SimInput::Text {
                text: String::new()
            }
            .check()
            .is_err()
        );
        assert!(
            SimInput::Text {
                text: "a".repeat(1001)
            }
            .check()
            .is_err()
        );
        let key = |times| SimInput::Key {
            key: SimKey::Backspace,
            times,
        };
        assert!(key(1).check().is_ok() && key(MAX_PRESSES).check().is_ok());
        assert!(key(0).check().is_err() && key(MAX_PRESSES + 1).check().is_err());
        assert!(SimInput::Home.check().is_ok());
    }
}
