//! What the person accepted for each extension: kept by the
//! [`crate::Extensions`] service beside the extensions, read and
//! decided on by the core.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::manifest::Manifest;
use crate::protocol::projects::ProjectId;

/// Every extension the person added, by id.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Accepted {
    #[serde(default)]
    pub extensions: BTreeMap<String, AcceptedExt>,
}

/// One added extension: the files the person saw when they pressed Add,
/// and where it is on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptedExt {
    /// The hash of the folder as added; a folder that differs stays off.
    pub hash: String,
    pub manifest: Manifest,
    /// The switch on the extension's row.
    pub on: bool,
    /// Projects where it is off ("Off in this project").
    #[serde(default)]
    pub off_in: BTreeSet<ProjectId>,
    /// "Run without the sandbox": its programs may run where there is no
    /// sandbox. Cleared by an update that brings more.
    #[serde(default)]
    pub unsandboxed: bool,
    /// Its background command's failures in a row; the fifth turns it
    /// off, and turning it on again clears them.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub failures: u32,
    /// The values the person set in its settings form, by key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, serde_json::Value>,
    /// A live draft an agent makes (ADR 0031, amendment 2026-12-06): read
    /// from its folder at each use, on only in its project. `None` for one
    /// the person added, whose files Ovra copied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<Draft>,
}

/// Where a live draft is and who made it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    /// The draft's folder in the task's copy, absolute.
    pub folder: std::path::PathBuf,
    /// The folder of the session that made it, which holds `folder`: read
    /// with no link on the way from it.
    pub root: std::path::PathBuf,
    /// The project it is on in, and only there.
    pub project: ProjectId,
    /// The session that made it live.
    pub session: crate::protocol::agents::SessionId,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}
