//! The sandbox: profiles and tool runs.

#[allow(clippy::wildcard_imports)]
use super::*;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{
    CommandLine, ExtProfile, Result, Sandbox, SandboxProfile, SandboxStatus, ServerProfile,
};
use std::sync::Mutex;

/// A sandbox that limits nothing: it records each profile and marks the
/// command line with `OVRA_FAKE_SANDBOX=1`, or fails when `fails`.
#[derive(Debug)]
pub struct FakeSandbox {
    pub status: SandboxStatus,
    pub fails: bool,
    pub wrapped: Mutex<Vec<SandboxProfile>>,
    /// The profile of each language server it wrapped.
    pub servers: Mutex<Vec<ServerProfile>>,
    /// The profile of each background run it wrapped.
    pub exts: Mutex<Vec<ExtProfile>>,
}

impl FakeSandbox {
    pub fn available() -> Self {
        Self {
            status: SandboxStatus::Available {
                name: "fake".into(),
                gaps: Vec::new(),
            },
            fails: false,
            wrapped: Mutex::default(),
            servers: Mutex::default(),
            exts: Mutex::default(),
        }
    }
}

impl Sandbox for FakeSandbox {
    fn status(&self) -> SandboxStatus {
        self.status.clone()
    }

    fn wrap(&self, profile: &SandboxProfile, mut line: CommandLine) -> Result<CommandLine> {
        lock(&self.wrapped).push(profile.clone());
        if self.fails {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "the fake sandbox fails",
            ));
        }
        line.env
            .push(("OVRA_FAKE_SANDBOX".into(), Some("1".into())));
        Ok(line)
    }

    fn contains_shell_commands(&self) -> bool {
        true
    }

    fn wrap_server(&self, profile: &ServerProfile, mut line: CommandLine) -> Result<CommandLine> {
        lock(&self.servers).push(profile.clone());
        if self.fails {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "the fake sandbox fails",
            ));
        }
        line.env
            .push(("OVRA_FAKE_SANDBOX".into(), Some("1".into())));
        Ok(line)
    }

    fn wrap_ext(&self, profile: &ExtProfile, mut line: CommandLine) -> Result<CommandLine> {
        lock(&self.exts).push(profile.clone());
        if self.fails || !self.wraps_ext() {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "the fake sandbox fails",
            ));
        }
        line.env
            .push(("OVRA_FAKE_SANDBOX".into(), Some("1".into())));
        Ok(line)
    }

    fn wraps_ext(&self) -> bool {
        matches!(self.status, SandboxStatus::Available { .. })
    }
}
