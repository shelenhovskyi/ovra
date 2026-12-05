//! Ovra's own extension, `ovra.languages`: the language servers,
//! formatters and linters Ovra knows, as a manifest.

use std::sync::LazyLock;

use super::Manifest;

/// The id of Ovra's own extension: its language servers, formatters and
/// linters.
pub const BUILTIN: &str = "ovra.languages";

static LANGUAGES: LazyLock<Manifest> = LazyLock::new(|| {
    Manifest::parse(include_bytes!("languages.json"), true)
        .unwrap_or_else(|e| panic!("ovra.languages does not read: {e}"))
});

/// Ovra's own extension, `ovra.languages`, built in.
pub fn builtin() -> &'static Manifest {
    &LANGUAGES
}

#[cfg(test)]
mod tests;
