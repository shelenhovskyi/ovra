//! Level 2's formatters and linters (`docs/specs/extensions.md`): which
//! apply to a file, their arguments, and what a linter's output says about
//! the file. Pure: running them is the `LanguageServers` service's.

use std::sync::LazyLock;

use serde::Deserialize;

use super::manifest::hidden;
use super::{LintOutput, Manifest};
use crate::protocol::ext::{ExtDiagnostic, ExtSeverity};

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

/// Whether a file named `name` (a base name) is one of `patterns`
/// (`*.<ext>`, which also matches `.<ext>`, or an exact name).
pub(crate) fn files_match(patterns: &[String], name: &str) -> bool {
    patterns.iter().any(|p| match p.strip_prefix('*') {
        Some(ext) => name.ends_with(ext),
        None => name == p,
    })
}

/// `args` with each `${file}` replaced by `file`, the file's absolute
/// path, which never starts with `-`.
pub(crate) fn substitute(args: &[String], file: &str) -> Vec<String> {
    args.iter().map(|a| a.replace("${file}", file)).collect()
}

/// The most findings one linter's output gives; the rest are dropped.
pub(crate) const MAX_FINDINGS: usize = 1_000;

/// The most bytes of a finding's message or code that are kept.
const MAX_TEXT: usize = 1 << 10;

/// `text` as a finding shows it: hidden characters dropped (a hidden
/// space or line break becomes a space), cut at [`MAX_TEXT`] bytes on a
/// character's edge, trimmed.
fn tidy(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        let c = match c {
            c if !hidden(c) => c,
            c if c.is_whitespace() => ' ',
            _ => continue,
        };
        if out.len() + c.len_utf8() > MAX_TEXT {
            break;
        }
        out.push(c);
    }
    out.trim().to_owned()
}

/// The file a linter checked, as it may name it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Checked<'a> {
    /// In the project, `/`-separated.
    pub(crate) rel: &'a str,
    /// Absolute, as `${file}` gave it.
    pub(crate) abs: &'a str,
    /// Its `file:` URI.
    pub(crate) uri: &'a str,
}

impl Checked<'_> {
    /// Whether `reported` names this file: its path in the project, its
    /// absolute path or URI, or stdin, which is where it read it.
    fn is(&self, reported: &str) -> bool {
        let slashed = |s: &str| s.replace('\\', "/");
        let reported = slashed(reported);
        if reported.starts_with("file:") {
            let decode = crate::lsp::uris::decode;
            return decode(&reported).is_some_and(|r| decode(self.uri).is_some_and(|u| r == u));
        }
        matches!(reported.as_str(), "-" | "<stdin>" | "stdin")
            || reported == slashed(self.abs)
            || reported.strip_prefix("./").unwrap_or(&reported) == self.rel
    }
}

/// What a linter wrote, read as `output` says, keeping only what is about
/// `file`. `cut`: the output stopped at the cap, so a last part line is
/// dropped and SARIF, which cannot be read in part, gives nothing. At
/// most [`MAX_FINDINGS`], their text tidied.
pub(crate) fn parse(
    output: LintOutput,
    stdout: &[u8],
    cut: bool,
    file: Checked<'_>,
    source: &str,
) -> Vec<ExtDiagnostic> {
    let text = String::from_utf8_lossy(stdout);
    match output {
        LintOutput::Sarif if cut => Vec::new(),
        LintOutput::Sarif => sarif(&text, file, source),
        LintOutput::Lines => {
            let whole = if cut {
                text.rfind('\n').map_or("", |end| &text[..end])
            } else {
                &text
            };
            whole
                .lines()
                .filter_map(|l| line(l, file, source))
                .take(MAX_FINDINGS)
                .collect()
        }
    }
}

#[derive(Deserialize)]
struct Sarif {
    #[serde(default)]
    runs: Vec<SarifRun>,
}

#[derive(Deserialize)]
struct SarifRun {
    #[serde(default)]
    results: Vec<SarifResult>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SarifResult {
    rule_id: Option<String>,
    level: Option<String>,
    message: SarifMessage,
    #[serde(default)]
    locations: Vec<SarifLocation>,
}

#[derive(Deserialize)]
struct SarifMessage {
    text: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SarifLocation {
    physical_location: Option<Physical>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Physical {
    artifact_location: Option<Artifact>,
    region: Option<Region>,
}

#[derive(Deserialize)]
struct Artifact {
    uri: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Region {
    start_line: Option<u32>,
    start_column: Option<u32>,
    end_line: Option<u32>,
    end_column: Option<u32>,
}

/// SARIF 2.1's results: `ruleId`, `level`, `message.text` and the first
/// location's file and region. Output that is not SARIF gives nothing.
fn sarif(text: &str, file: Checked<'_>, source: &str) -> Vec<ExtDiagnostic> {
    let Ok(sarif) = serde_json::from_str::<Sarif>(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for result in sarif.runs.into_iter().flat_map(|r| r.results) {
        if out.len() == MAX_FINDINGS {
            break;
        }
        let place = result
            .locations
            .into_iter()
            .next()
            .and_then(|l| l.physical_location);
        let (uri, region) = place.map_or((None, None), |p| {
            (p.artifact_location.and_then(|a| a.uri), p.region)
        });
        // A result that names no file can only be about the one it read.
        if uri.is_some_and(|u| !file.is(&u)) {
            continue;
        }
        let message = tidy(result.message.text.as_deref().unwrap_or_default());
        if message.is_empty() {
            continue;
        }
        let severity = match result.level.as_deref() {
            Some("error") => ExtSeverity::Error,
            Some("note" | "none") => ExtSeverity::Info,
            _ => ExtSeverity::Warning,
        };
        let region = region.unwrap_or(Region {
            start_line: None,
            start_column: None,
            end_line: None,
            end_column: None,
        });
        out.push(ExtDiagnostic {
            line: region.start_line.unwrap_or(1).max(1),
            column: region.start_column,
            end_line: region.end_line,
            end_column: region.end_column,
            severity,
            message,
            source: source.to_owned(),
            code: result.rule_id.map(|c| tidy(&c)).filter(|c| !c.is_empty()),
        });
    }
    out
}

/// `file:line:column: severity: message`; the column and the severity may
/// be left out. The file is everything before the first `:<digits>:`, so
/// a Windows drive's colon stays part of it.
fn line(text: &str, file: Checked<'_>, source: &str) -> Option<ExtDiagnostic> {
    let (at, line, column, rest) = text.match_indices(':').find_map(|(at, _)| {
        let (line, rest) = number(&text[at + 1..])?;
        let rest = rest.strip_prefix(':')?;
        match number(rest) {
            Some((column, after)) => Some((at, line, Some(column), after.strip_prefix(':')?)),
            None => Some((at, line, None, rest)),
        }
    })?;
    if at == 0 || !file.is(&text[..at]) {
        return None;
    }
    let rest = rest.trim();
    let (severity, message) = match rest.split_once(':') {
        Some((word, message)) => match word.trim().to_ascii_lowercase().as_str() {
            "error" | "fatal" => (ExtSeverity::Error, message.trim()),
            "warning" | "warn" => (ExtSeverity::Warning, message.trim()),
            "note" | "info" | "hint" => (ExtSeverity::Info, message.trim()),
            _ => (ExtSeverity::Warning, rest),
        },
        None => (ExtSeverity::Warning, rest),
    };
    let message = tidy(message);
    if message.is_empty() {
        return None;
    }
    Some(ExtDiagnostic {
        line: line.max(1),
        column,
        end_line: None,
        end_column: None,
        severity,
        message,
        source: source.to_owned(),
        code: None,
    })
}

/// A number at the start of `text`, and what follows it.
fn number(text: &str) -> Option<(u32, &str)> {
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    Some((text[..end].parse().ok()?, &text[end..]))
}

#[cfg(test)]
mod tests;
