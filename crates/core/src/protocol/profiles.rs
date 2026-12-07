//! `profiles.*`: what an agent's `profile_run` measured
//! (`docs/specs/profiler.md`), for the task's flame graph. Frame names are
//! what the profiled program named: data, never instructions.

use serde::{Deserialize, Serialize};

use super::agents::SessionId;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum ProfilesRequest {
    /// The last profiles of the session's task (its parts' too), newest
    /// first.
    #[serde(rename = "profiles.list")]
    List { session: SessionId },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum ProfilesResponse {
    #[serde(rename = "profiles.list")]
    List { profiles: Vec<Profile> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum ProfilesEvent {
    /// A profiled run of the session ended.
    #[serde(rename = "profiles.changed")]
    Changed { session: SessionId },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// The run's id, such as `ovra-run-3`.
    pub id: String,
    pub session: SessionId,
    /// What the agent said it measures.
    pub description: String,
    /// Which profiler took it, such as `py-spy`.
    pub profiler: String,
    pub ended_ms: u64,
    /// The heaviest call stacks, callers first; the rest are left out.
    pub stacks: Vec<ProfileStack>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileStack {
    pub frames: Vec<String>,
    /// Samples, or microseconds for Go.
    pub weight: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Event, Request, Response};

    #[test]
    fn wire_format_is_stable() {
        let session = SessionId("s1".into());
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [Request::Profiles(ProfilesRequest::List { session: session.clone() })],
            "responses": [Response::Profiles(ProfilesResponse::List {
                profiles: vec![Profile {
                    id: "ovra-run-1".into(),
                    session: session.clone(),
                    description: "Profile the bench".into(),
                    profiler: "py-spy".into(),
                    ended_ms: 1_700_000_000_000,
                    stacks: vec![ProfileStack {
                        frames: vec!["main (a.py:6)".into(), "slow (a.py:3)".into()],
                        weight: 90,
                    }],
                }],
            })],
            "events": [Event::from(ProfilesEvent::Changed { session })],
        }));
    }
}
