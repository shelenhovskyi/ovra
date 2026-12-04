//! `simulator.*`: the iOS Simulator in the side panel (ADR 0023,
//! `docs/specs/simulator.md`). Agents reach simulators through their own
//! IDE tools (`Core::simulator_*`), not through these requests.

use serde::{Deserialize, Serialize};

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
    /// Installs AXe (taps and typing) with the person's Homebrew in a new
    /// terminal of `project`, which the person watches. Answers
    /// `terminals.opened`.
    #[serde(rename = "simulator.install_axe")]
    InstallAxe {
        project: ProjectId,
        size: super::terminals::TermSize,
    },
    /// The running simulator's screen now. Answers `simulator.screen`.
    #[serde(rename = "simulator.screen")]
    Screen { device: DeviceId },
    /// Shows the running simulator in Xcode's Simulator window too, for
    /// what is easier there (signing in, the keyboard). Answers `ok`.
    #[serde(rename = "simulator.window")]
    Window { device: DeviceId },
    /// A tap, swipe, text or button press. Answers `ok`.
    #[serde(rename = "simulator.input")]
    Input { device: DeviceId, input: SimInput },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum SimulatorResponse {
    #[serde(rename = "simulator.status")]
    Status(SimulatorStatus),
    #[serde(rename = "simulator.screen")]
    Screen(SimScreen),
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
}

/// A screenshot: `png` is base64, `width` and `height` are pixels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimScreen {
    pub png: String,
    pub width: u32,
    pub height: u32,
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
            Self::Tap { x, y } => on(x) && on(y),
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
                Request::Simulator(SimulatorRequest::Screen { device: device() }),
                Request::Simulator(SimulatorRequest::Window { device: device() }),
                Request::Simulator(SimulatorRequest::InstallAxe { project: ProjectId("p".into()), size: crate::protocol::terminals::TermSize { cols: 80, rows: 24 } }),
                Request::Simulator(SimulatorRequest::Input { device: device(), input: SimInput::Tap { x: 5000, y: 10_000 } }),
                Request::Simulator(SimulatorRequest::Input { device: device(), input: SimInput::Swipe { from_x: 1, from_y: 2, to_x: 3, to_y: 4 } }),
                Request::Simulator(SimulatorRequest::Input { device: device(), input: SimInput::Text { text: "hi".into() } }),
                Request::Simulator(SimulatorRequest::Input { device: device(), input: SimInput::Key { key: SimKey::SelectAll, times: 1 } }),
                Request::Simulator(SimulatorRequest::Input { device: device(), input: SimInput::Home }),
            ],
            "responses": [
                Response::Simulator(SimulatorResponse::Status(SimulatorStatus {
                    found: SimFound {
                        available: true,
                        touch: false,
                        devices: vec![SimDevice { id: device(), name: "iPhone 16".into(), runtime: "iOS 18.2".into(), booted: true }],
                    },
                    mobile: true, shared: vec![device()],
                })),
                Response::Simulator(SimulatorResponse::Screen(SimScreen { png: "iVBO".into(), width: 1179, height: 2556 })),
            ],
        }));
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
