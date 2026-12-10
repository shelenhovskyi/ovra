//! Keys and passwords in the lines an agent added: one warning of
//! `review.warnings` (`ReviewWarningKind::Key`), so the person sees
//! "config.ts:12 looks like an AWS key" before Keep or Upload, and the
//! task's lead hears it with the request for review. Patterns in the
//! style of gitleaks: the token prefixes the audit log and the `@`
//! context's check already know, private key blocks, JWTs, and a
//! `password = "..."` assignment whose value looks random. It never
//! blocks anything: a test key on purpose is normal work.

use sha2::{Digest, Sha256};

use super::warnings::{PER_FILE, at, clean_path, diff_lines};
use crate::protocol::review::{ChangedBy, FileChange, ReviewWarning, ReviewWarningKind};

/// The `Key` warnings of `files`, each with its unified diff: added lines
/// of the agent's files only, at most [`PER_FILE`] a file, without the
/// lines the person called fine (`fine`, by [`fine_key`]).
pub(super) fn warnings<'a>(
    files: impl IntoIterator<Item = (&'a FileChange, Option<&'a str>)>,
    fine: &[String],
) -> Vec<ReviewWarning> {
    let mut out = Vec::new();
    for (file, patch) in files {
        let Some(patch) = patch.filter(|_| file.by != ChangedBy::Outside) else {
            continue;
        };
        let found = diff_lines(patch)
            .into_iter()
            .filter(|l| l.added)
            .filter_map(|l| in_line(&l.text).map(|kind| (l, kind)))
            .filter(|(l, _)| !fine.contains(&fine_key(&clean_path(&file.path), &l.text)))
            .take(PER_FILE)
            .map(|(l, kind)| ReviewWarning {
                // What it looks like, never the key itself.
                text: Some(kind.to_owned()),
                ..at(ReviewWarningKind::Key, &file.path, &l)
            });
        out.extend(found);
    }
    out
}

/// What remembers that the person called the line `text` of `path` (as
/// the warning names it, [`clean_path`]) fine: a hash, so Ovra's state
/// does not keep the key.
pub(super) fn fine_key(path: &str, text: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(path.as_bytes());
    hash.update([0]);
    hash.update(text.trim().as_bytes());
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// The added line `line` of `path` in `patch`, when it looks like a key.
pub(super) fn line_text(patch: &str, line: u32) -> Option<String> {
    diff_lines(patch)
        .into_iter()
        .find(|l| l.added && l.number == line && in_line(&l.text).is_some())
        .map(|l| l.text)
}

/// For the task's lead, after "asked for review": where the agent's
/// added lines look like keys, or nothing.
pub(super) fn lead_note(warnings: &[ReviewWarning]) -> String {
    let places: Vec<String> = warnings
        .iter()
        .filter(|w| w.kind == ReviewWarningKind::Key)
        .map(|w| {
            let line = w.line.map(|n| format!(":{n}")).unwrap_or_default();
            format!(
                "{}{line} ({})",
                w.path,
                w.text.as_deref().unwrap_or("a key")
            )
        })
        .collect();
    if places.is_empty() {
        return String::new();
    }
    format!(
        ". Lines it added look like keys or passwords: {}. Unless one is meant to be there (a \
         made-up test value), have it taken out and read from the environment before the person \
         looks; the person sees the same warning",
        crate::untrusted::untrusted("agent", &places.join(", "))
    )
}

/// What `request_review` found for the lead about `worker`'s open item
/// (`lead_note`), once: it goes with the next "asked for review".
pub(super) fn said(core: &crate::Core, worker: &crate::protocol::agents::SessionId) -> String {
    let Some(entry) = super::review::of_session(core, worker).filter(|e| !e.keys_said.is_empty())
    else {
        return String::new();
    };
    super::review::update_unseen(core, &entry.id, |e| e.keys_said.clear())
        .map(|_| entry.keys_said)
        .unwrap_or_default()
}

/// The shortest value of a `password = "..."` assignment that counts.
const MIN_VALUE: usize = 8;
/// Bits per character a value needs to look random rather than a word.
const MIN_ENTROPY: f64 = 3.0;
/// The shortest token after its prefix; a prefix alone is a word.
const MIN_TAIL: usize = 16;

/// Words that name a secret in an assignment, compared in lower case.
const SECRET_NAMES: [&str; 8] = [
    "password",
    "passwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "access_key",
    "private_key",
];

/// Values that stand for a secret rather than hold one.
const PLACEHOLDERS: [&str; 10] = [
    "${",
    "{{",
    "<",
    "process.env",
    "os.environ",
    "getenv",
    "example",
    "changeme",
    "xxxx",
    "****",
];

/// What the line `text` seems to hold, as "an AWS key"; `None` for most
/// lines.
pub(super) fn in_line(text: &str) -> Option<&'static str> {
    if text.contains("PRIVATE KEY-----") {
        return Some("a private key");
    }
    words(text)
        .find_map(token)
        .or_else(|| assigned(text).then_some("a password or secret"))
}

/// The words of `text` that could be tokens: runs of token bytes. `=`
/// ends a word, so `GITLAB=glpat-...` in an env file is two.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || "-_.+/".contains(c)))
        .filter(|w| !w.is_empty())
}

/// The kind of token `word` is: a known prefix with a long, mixed tail,
/// or the three parts of a JWT.
fn token(word: &str) -> Option<&'static str> {
    if word.starts_with("eyJ") {
        let parts: Vec<&str> = word.split('.').collect();
        let jwt = parts.len() == 3 && parts.iter().all(|p| p.len() >= 10);
        return jwt.then_some("a token (JWT)");
    }
    let (prefix, kind) = crate::audit::TOKEN_KINDS
        .iter()
        .chain(&crate::context::MORE_KINDS)
        .find(|(prefix, _)| word.starts_with(prefix))?;
    let tail = &word[prefix.len()..];
    let mixed =
        tail.bytes().any(|b| b.is_ascii_digit()) && tail.bytes().any(|b| b.is_ascii_alphabetic());
    (tail.len() >= MIN_TAIL && mixed).then_some(*kind)
}

/// Whether `text` sets a secret's name to a quoted value that looks
/// random: `password = "..."`, `"api_key": '...'`, `TOKEN := "..."`.
fn assigned(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    SECRET_NAMES.iter().any(|name| {
        lower.match_indices(name).any(|(at, _)| {
            let rest = &text[at + name.len()..];
            // The rest of the name (`_hash`, `"`), then `=`, `:`, `:=` or `=>`.
            let rest = rest.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
            let rest = rest.trim_start_matches(['"', '\'', ' ', '\t']);
            let Some(rest) = ["=>", ":=", "=", ":"]
                .iter()
                .find_map(|op| rest.strip_prefix(op))
            else {
                return false;
            };
            // Not `==`: a comparison.
            if rest.starts_with('=') {
                return false;
            }
            quoted(rest.trim_start()).is_some_and(random)
        })
    })
}

/// The value of a string that starts `text`, up to its closing quote.
fn quoted(text: &str) -> Option<&str> {
    let quote = text
        .chars()
        .next()
        .filter(|c| matches!(c, '"' | '\'' | '`'))?;
    let rest = &text[1..];
    rest.find(quote).map(|end| &rest[..end])
}

/// Whether `value` looks like a generated secret: long enough, no
/// placeholder, and as varied as random characters are.
fn random(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    value.len() >= MIN_VALUE
        && !value.contains(char::is_whitespace)
        && !PLACEHOLDERS.iter().any(|p| lower.contains(p))
        && entropy(value) >= MIN_ENTROPY
}

/// Shannon entropy of `value`'s characters, in bits per character.
fn entropy(value: &str) -> f64 {
    let mut counts = std::collections::BTreeMap::new();
    for c in value.chars() {
        *counts.entry(c).or_insert(0u32) += 1;
    }
    let len = f64::from(u32::try_from(value.chars().count()).unwrap_or(u32::MAX));
    counts
        .values()
        .map(|&n| {
            let p = f64::from(n) / len;
            -p * p.log2()
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::in_line;

    /// A token-like tail, built at run time so this file holds no string
    /// a secret scanner would stop.
    fn tail(len: usize) -> String {
        "a7Kq2Zr9Xw4Lm8Pt3Vn6Bc1Hd5Fj0Gs"
            .chars()
            .cycle()
            .take(len)
            .collect()
    }

    fn upper(len: usize) -> String {
        tail(len).to_ascii_uppercase()
    }

    #[test]
    fn known_kinds_are_named_and_ordinary_lines_pass() {
        let lines = [
            format!("aws_id = {}{}{}", "AK", "IA", upper(16)),
            format!("const t = \"{}{}{}\";", "gh", "p_", tail(36)),
            format!("token: {}{}{}", "github_", "pat_", tail(40)),
            format!("GITLAB={}{}{}", "glp", "at-", tail(20)),
            format!("slack = '{}{}{}'", "xo", "xb-", tail(24)),
            format!("STRIPE={}{}{}", "sk_li", "ve_", tail(24)),
            format!("key = \"{}{}{}\"", "AI", "za", tail(35)),
            format!("-----BEGIN RSA {}", "PRIVATE KEY-----"),
            format!(
                "auth = '{}{}{}.{}.{}'",
                "ey",
                "J",
                tail(20),
                tail(30),
                tail(20)
            ),
            format!("password = \"{}\"", tail(14)),
            format!("  \"client_secret\": \"{}\",", tail(24)),
            format!("DB_PASSWORD := `{}`", tail(12)),
            // Not keys: names in code, placeholders, words, comparisons.
            "password: String,".to_owned(),
            "let token = read_token()?;".to_owned(),
            "password = \"${DB_PASSWORD}\"".to_owned(),
            "password = \"changeme-please\"".to_owned(),
            "password = \"aaaaaaaaaaaa\"".to_owned(),
            "if password == \"hunter2hunter2\" {".to_owned(),
            "secret = os.environ['SECRET']".to_owned(),
            "the AKIA prefix starts an AWS key".to_owned(),
            "import { skipLongNames } from './sk-learn-helpers';".to_owned(),
        ];
        let found: Vec<String> = lines
            .iter()
            .enumerate()
            .map(|(i, line)| format!("{i}: {}", in_line(line).unwrap_or("-")))
            .collect();
        insta::assert_snapshot!(found.join("\n"));
    }
}
