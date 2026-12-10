//! `update.*`: Ovra updating itself (`docs/specs/updates.md`, ADR 0043).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum UpdateRequest {
    #[serde(rename = "update.get")]
    Get,
    /// Looks for a newer build now, as the timer would.
    #[serde(rename = "update.check")]
    Check,
    #[serde(rename = "update.set_channel")]
    SetChannel { channel: UpdateChannel },
    /// Installs the build that is ready and starts Ovra again.
    #[serde(rename = "update.restart")]
    Restart,
    /// The person saw What's new for this version.
    #[serde(rename = "update.seen")]
    Seen,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum UpdateResponse {
    #[serde(rename = "update.state")]
    State(UpdateState),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum UpdateEvent {
    #[serde(rename = "update.changed")]
    Changed(UpdateState),
}

/// Which builds Ovra takes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateChannel {
    #[default]
    Stable,
    /// Earlier builds, a few days before Stable.
    Beta,
}

impl UpdateChannel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Beta => "beta",
        }
    }
}

/// A newer build and its notes (Markdown).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateState {
    /// Whether this build updates itself: only release builds do.
    pub available: bool,
    pub channel: UpdateChannel,
    /// The running version.
    pub version: String,
    /// Looking for, or downloading, a newer build now.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub busy: bool,
    /// A downloaded, verified build waiting for Restart to update.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ready: Option<Release>,
    /// Restart to update was pressed while agents work: Ovra restarts once
    /// nothing runs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waiting: bool,
    /// What this version brought, until the person saw it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whats_new: Option<Release>,
    /// When Ovra last finished looking (milliseconds since the epoch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_at_ms: Option<u64>,
    /// Why the last look failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Event, Request, Response};

    #[test]
    fn wire_format_is_stable() {
        let state = UpdateState {
            available: true,
            channel: UpdateChannel::Beta,
            version: "0.2.0".into(),
            busy: false,
            ready: Some(Release {
                version: "0.3.0-beta.1".into(),
                notes: "- Faster".into(),
            }),
            waiting: true,
            whats_new: None,
            checked_at_ms: Some(1_000),
            problem: None,
        };
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::Update(UpdateRequest::Get),
                Request::Update(UpdateRequest::Check),
                Request::Update(UpdateRequest::SetChannel { channel: UpdateChannel::Beta }),
                Request::Update(UpdateRequest::Restart),
                Request::Update(UpdateRequest::Seen),
            ],
            "responses": [Response::Update(UpdateResponse::State(state))],
            "events": [Event::from(UpdateEvent::Changed(UpdateState::default()))],
        }));
    }
}
