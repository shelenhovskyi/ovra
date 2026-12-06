//! What the person accepted for each extension: kept by the
//! [`crate::services::Extensions`] service beside the extensions, read and
//! decided on by the core.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::Manifest;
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
    /// The values the person set in its settings form, by key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, serde_json::Value>,
}
