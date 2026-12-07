//! The lines between Ovra and its script worker: JSON, one per line. Ovra
//! sends [`Start`], the worker answers [`FromWorker`] lines, and Ovra sends
//! an [`Answer`] after each call.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The script and how far it may go.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Start {
    pub(crate) code: String,
    pub(crate) functions: Vec<String>,
    pub(crate) time_ms: u64,
    pub(crate) calls: usize,
    pub(crate) memory: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FromWorker {
    Call { name: String, arguments: Value },
    Done(Done),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Done {
    pub(crate) result: Result<Value, String>,
    pub(crate) printed: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Answer {
    Value(Value),
    Error(String),
}
