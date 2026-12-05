//! Ovra extensions (ADR 0031, `docs/specs/extensions.md`): what an
//! extension's `ovra-extension.json` brings and the checks it must pass.
//! Pure: nothing here reads files or runs anything.

mod manifest;

pub use manifest::{
    Background, BackgroundRun, Command, Event, Formatter, Language, LintOutput, Linter,
    MANIFEST_FILE, MAX_MANIFEST_BYTES, Manifest, ManifestError, Run, Server, Setting, SettingKind,
    Viewer, viewer_may_open,
};

#[cfg(test)]
mod tests;
