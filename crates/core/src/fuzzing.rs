//! Entry points for the fuzz targets in `fuzz/` (`just fuzz`): the checks
//! that read text an agent or a project controls. Built only with the
//! `fuzzing` feature; each target states its invariants beside the call.

use std::path::Path;

use crate::policy::full::{Guard, asks};
use crate::protocol::agents::{ToolCall, ToolKind};
use crate::protocol::policy::Policy;

/// Whether Full access asks about `command`, run by a worker in its copy
/// in Ovra's data folder, as the command corpus test places it.
pub fn full_access_asks(command: &str) -> bool {
    let policy = Policy::default();
    let data = Path::new("/Users/me/Library/Application Support/dev.ovra.app");
    let guard = Guard {
        policy: &policy,
        data_dir: Some(data),
        project_copies: None,
        copies: &[],
        drafts: false,
    };
    let call = ToolCall {
        kind: ToolKind::Execute,
        paths: Vec::new(),
        command: Some(command.to_owned()),
        url: None,
    };
    asks(&guard, "Bash", &call, &data.join("worktrees/44c2/t16/shop")).is_some()
}

/// A host as the allowlist keeps it ([`crate::netproxy`]).
pub fn allowlist_host(raw: &str) -> Result<String, &'static str> {
    crate::netproxy::parse_host(raw)
}
