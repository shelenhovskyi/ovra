//! `ondevice.*`: what the computer does by itself, without an agent or the
//! network: dictation into message boxes and a small model that names
//! tasks (`docs/specs/on-device.md`). Only a Mac with macOS 26 has either
//! today; elsewhere both are `false` and nothing changes.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum OnDeviceRequest {
    /// What this computer can do. Answers `ondevice.state`.
    #[serde(rename = "ondevice.get")]
    Get,
    /// Turns naming tasks with the computer's own model on or off (on by
    /// default); off, or where it cannot, Claude names them as before.
    /// Answers `ondevice.state`.
    #[serde(rename = "ondevice.set_names")]
    SetNames { on: bool },
    /// Starts listening to the microphone. Answers `ok` once it listens;
    /// `ondevice.heard` follows as words come, and `ondevice.stopped` ends
    /// it. A second start while it listens ends the first.
    #[serde(rename = "ondevice.listen")]
    Listen,
    /// Stops listening; the last words still come, then `ondevice.stopped`.
    #[serde(rename = "ondevice.stop")]
    Stop,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum OnDeviceResponse {
    #[serde(rename = "ondevice.state")]
    State(OnDeviceState),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum OnDeviceEvent {
    /// Everything heard since `ondevice.listen`, the latest words still
    /// open to change: each event replaces the one before.
    #[serde(rename = "ondevice.heard")]
    Heard { text: String },
    /// Listening ended: asked to, or `problem` says why it could not go on.
    #[serde(rename = "ondevice.stopped")]
    Stopped {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        problem: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnDeviceState {
    /// Whether the computer can turn speech into text by itself.
    pub dictation: bool,
    /// Whether it has a model of its own for small text jobs.
    pub model: bool,
    /// Whether that model names tasks (the person's switch, on by default).
    pub names: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Event, Request, Response};

    #[test]
    fn wire_format_is_stable() {
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::OnDevice(OnDeviceRequest::Get),
                Request::OnDevice(OnDeviceRequest::SetNames { on: false }),
                Request::OnDevice(OnDeviceRequest::Listen),
                Request::OnDevice(OnDeviceRequest::Stop),
            ],
            "responses": [Response::OnDevice(OnDeviceResponse::State(OnDeviceState {
                dictation: true,
                model: true,
                names: false,
            }))],
            "events": [
                Event::from(OnDeviceEvent::Heard { text: "Fix the export".into() }),
                Event::from(OnDeviceEvent::Stopped { problem: None }),
                Event::from(OnDeviceEvent::Stopped {
                    problem: Some("Ovra may not use the microphone".into()),
                }),
            ],
        }));
    }
}
