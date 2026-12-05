//! Ovra extensions (ADR 0031, `docs/specs/extensions.md`): what an
//! extension's `ovra-extension.json` brings, the checks it must pass, the
//! sentences the person reads before adding it, and whether an update
//! brings more than the person accepted. Pure: nothing here reads files or
//! runs anything.

mod accepted;
pub(crate) mod handle;
mod manifest;
mod reach;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "formatters and linters run from the next commit on"
    )
)]
mod tools;
mod words;

pub use accepted::{Accepted, AcceptedExt};
pub use manifest::{
    Background, BackgroundRun, Command, Event, Formatter, Language, LintOutput, Linter,
    MANIFEST_FILE, MAX_MANIFEST_BYTES, Manifest, ManifestError, Run, Server, Setting, SettingKind,
    Viewer, folder_path_ok, viewer_may_open,
};
pub use reach::adds_reach;
pub use tools::{BUILTIN, builtin};
pub use words::sentences;

#[cfg(test)]
mod tests;
