//! Ovra extensions (ADR 0031, `docs/specs/extensions.md`): what an
//! extension's `ovra-extension.json` brings, the checks it must pass, the
//! sentences the person reads before adding it, and whether an update
//! brings more than the person accepted, and level 2's formatters and
//! linters. Only `handle` and `run` call services; the rest is pure.

use ovra_services::ext::accepted;
pub(crate) mod agent_side;
pub(crate) mod background;
mod commands;
mod drafts;
pub(crate) mod handle;
pub(crate) use ovra_services::ext::manifest;
mod python;
mod reach;
pub(crate) mod run;
pub mod screen;
mod screens;
mod settings;
mod tools;
mod words;

pub use accepted::{Accepted, AcceptedExt, Draft};
pub use agent_side::SERVER_PREFIX as EXT_SERVER_PREFIX;
pub use manifest::{
    AgentTool, Background, BackgroundRun, Command, EXT_PLACEHOLDER, Event, Formatter, InputKind,
    Language, LintOutput, Linter, LogSource, MANIFEST_FILE, MAX_MANIFEST_BYTES, Manifest,
    ManifestError, Run, Server, Setting, SettingKind, SideTab, ToolInput, Use, Viewer,
    folder_path_ok, input_fits, viewer_may_open,
};
pub use python::preamble as python_preamble;
pub use reach::adds_reach;
pub use screens::{OpenedScreen, ScreenFile, ScreensHere};
pub use tools::{BUILTIN, builtin};
pub use words::sentences;

#[cfg(test)]
mod tests;
