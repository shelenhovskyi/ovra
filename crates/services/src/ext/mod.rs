//! What an extension is made of: its manifest, and what the person accepted.

pub mod accepted;
pub mod manifest;

pub use accepted::{Accepted, AcceptedExt, Draft};
pub use manifest::{
    AgentTool, Background, BackgroundRun, Command, EXT_PLACEHOLDER, Event, Formatter, InputKind,
    Language, LintOutput, Linter, LogSource, MANIFEST_FILE, MAX_MANIFEST_BYTES, Manifest,
    ManifestError, Run, Server, Setting, SettingKind, SideTab, ToolInput, Use, Viewer,
    folder_path_ok, input_fits, viewer_may_open,
};
