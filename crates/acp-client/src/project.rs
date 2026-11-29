//! What a project's own settings for the ACP agents would load once the
//! person trusts the project (`docs/specs/more-agents.md`, step 6): every
//! file under each agent's settings folders and files (`.gemini/`, `.env`,
//! `.codex/`) in the project or a folder above it up to the repository's
//! root. The trust card lists them, and their fingerprint changes with any
//! of them, so a change asks for trust again.
//!
//! A link is followed while it points inside the repository (the project
//! without one), as the agent follows it; one pointing out of it counts by
//! its target only. Past the walk's limits the fingerprint is new each
//! time, so such settings are never trusted: Ovra cannot say what changed.
//!
//! A project with none of these has no configuration here, so the trust it
//! had before stays as it was.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use ovra_core::protocol::agents::{ConfigItem, ConfigKind, ProjectAgentConfig};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Entries walked in all; past this the settings cannot be trusted.
const MAX_FILES: usize = 10_000;
/// Bytes read in all; past this the settings cannot be trusted.
const MAX_BYTES: u64 = 64 << 20;
/// Folder depth walked under a settings folder.
const MAX_DEPTH: usize = 8;
/// Settings files bigger than this are not parsed for the card.
const MAX_PARSED: usize = 1 << 20;
/// Entries listed per item; the rest are counted.
const MAX_ENTRIES: usize = 50;
/// Words that mark the next word, or what follows `=`, as a secret.
const SECRET_WORDS: [&str; 9] = [
    "token",
    "key",
    "secret",
    "password",
    "passwd",
    "auth",
    "authorization",
    "bearer",
    "credentials",
];

/// What `names` hold in `root` and above it up to the repository's root.
pub(crate) fn inspect(root: &Path, names: &[&str]) -> ProjectAgentConfig {
    let (found, top) = searched(root, names);
    if found.is_empty() {
        return ProjectAgentConfig::default();
    }
    let mut walk = Walk {
        hash: Sha256::new(),
        inside: top.canonicalize().unwrap_or(top),
        files: Vec::new(),
        odd: Vec::new(),
        seen: BTreeSet::new(),
        count: 0,
        bytes: 0,
        over: false,
    };
    walk.hash.update(b"ovra-acp-project-config-v2\0");
    for path in &found {
        let label = label(root, path);
        field(&mut walk.hash, label.as_bytes());
        walk.entry(path, &label, 0);
    }
    let mut items = Vec::new();
    if walk.over {
        // Never the same twice: what is past the limits could change unseen.
        walk.hash.update(rand::random::<[u8; 32]>());
        items.push(ConfigItem {
            path: label(root, &found[0]),
            kind: ConfigKind::Unreadable,
            entries: vec![format!(
                "more than {MAX_FILES} files, {} MiB or {MAX_DEPTH} folders deep: too much to check",
                MAX_BYTES >> 20
            )],
        });
    }
    describe(&walk.files, &walk.odd, &mut items);
    ProjectAgentConfig {
        fingerprint: walk
            .hash
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
        items,
    }
}

/// Each of `names` that is there, in `root` and every folder above it up to
/// the first with `.git` (only `root` without one), and that top folder.
/// The agents' own folders in the home folder are not the project's.
/// Something that cannot be checked counts as there, as the session's
/// refusal counts it.
pub(crate) fn searched(root: &Path, names: &[&str]) -> (Vec<PathBuf>, PathBuf) {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    searched_below(root, names, home.as_deref())
}

/// [`searched`], with `home` as the home folder.
fn searched_below(root: &Path, names: &[&str], home: Option<&Path>) -> (Vec<PathBuf>, PathBuf) {
    let there = |p: &Path| {
        std::fs::symlink_metadata(p)
            .map_or_else(|e| e.kind() != std::io::ErrorKind::NotFound, |_| true)
    };
    let up_to_root: Vec<&Path> = match root.ancestors().position(|d| there(&d.join(".git"))) {
        Some(top) => root.ancestors().take(top + 1).collect(),
        None => vec![root],
    };
    let top = up_to_root
        .last()
        .map_or_else(|| root.to_path_buf(), |p| p.to_path_buf());
    let found = up_to_root
        .into_iter()
        .filter(|dir| {
            let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
            home.map(real) != Some(real(dir))
        })
        .flat_map(|dir| names.iter().map(move |f| dir.join(f)))
        .filter(|p| there(p))
        .collect();
    (found, top)
}

/// `dir` relative to `root`, `/`-separated, with `..` for a folder above.
fn label(root: &Path, dir: &Path) -> String {
    for (up, above) in root.ancestors().enumerate() {
        if let Ok(rest) = dir.strip_prefix(above) {
            let rest = rest.to_string_lossy().replace('\\', "/");
            return "../".repeat(up) + &rest;
        }
    }
    dir.to_string_lossy().into_owned()
}

/// A length, then the bytes: no two lists of fields hash the same.
fn field(hash: &mut Sha256, bytes: &[u8]) {
    hash.update((bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
}

/// A file the card reads: where it is and, when small enough, its bytes.
struct Seen {
    label: String,
    bytes: Option<Vec<u8>>,
}

struct Walk {
    hash: Sha256,
    /// Links are followed only to here (canonical).
    inside: PathBuf,
    files: Vec<Seen>,
    /// Entries the card shows as not checked, with why.
    odd: Vec<(String, String)>,
    /// Canonical folders walked, so a link loop ends.
    seen: BTreeSet<PathBuf>,
    count: usize,
    bytes: u64,
    over: bool,
}

impl Walk {
    fn entry(&mut self, path: &Path, label: &str, depth: usize) {
        if self.over {
            return;
        }
        self.count += 1;
        if self.count > MAX_FILES || depth > MAX_DEPTH {
            self.over = true;
            return;
        }
        let Ok(meta) = std::fs::symlink_metadata(path) else {
            return self.odd(b'u', label, "could not be read");
        };
        if meta.file_type().is_symlink() {
            let target = std::fs::read_link(path).unwrap_or_default();
            self.hash.update(b"l");
            field(&mut self.hash, target.as_os_str().as_encoded_bytes());
            match path.canonicalize() {
                // The agent follows it: what it points to is what loads.
                Ok(real) if real.starts_with(&self.inside) => self.real(&real, label, depth),
                _ => self.odd_unhashed(label, "a link out of the repository, not checked"),
            }
        } else {
            self.real(path, label, depth);
        }
    }

    /// `path`, no link, shown as `label`.
    fn real(&mut self, path: &Path, label: &str, depth: usize) {
        // Not `metadata`: an entry swapped for a link since is not followed.
        let Ok(meta) = std::fs::symlink_metadata(path) else {
            return self.odd(b'u', label, "could not be read");
        };
        if meta.is_dir() {
            let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
            if !self.seen.insert(real) {
                return self.odd(b'c', label, "a folder already checked");
            }
            self.hash.update(b"d");
            field(&mut self.hash, label.as_bytes());
            let Ok(entries) = std::fs::read_dir(path) else {
                return self.odd(b'u', label, "could not be read");
            };
            let mut names: Vec<OsString> = entries.flatten().map(|e| e.file_name()).collect();
            names.sort();
            for name in names {
                field(&mut self.hash, name.as_encoded_bytes());
                let shown = format!("{label}/{}", name.to_string_lossy());
                self.entry(&path.join(&name), &shown, depth + 1);
            }
        } else if meta.is_file() {
            self.file(path, label);
        } else {
            self.odd(b'o', label, "not a file or folder");
        }
    }

    fn file(&mut self, path: &Path, label: &str) {
        let Some(file) = open(path) else {
            return self.odd(b'u', label, "could not be read");
        };
        let left = MAX_BYTES.saturating_sub(self.bytes);
        let mut limited = file.take(left + 1);
        let mut content = Sha256::new();
        let mut kept = Vec::new();
        let mut buf = vec![0u8; 64 << 10];
        let mut read = 0u64;
        loop {
            match limited.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    content.update(&buf[..n]);
                    if kept.len() <= MAX_PARSED {
                        kept.extend_from_slice(&buf[..n]);
                    }
                    read += n as u64;
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return self.odd(b'u', label, "could not be read"),
            }
        }
        self.bytes += read;
        if read > left {
            self.over = true;
            return;
        }
        self.hash.update(b"f");
        field(&mut self.hash, label.as_bytes());
        self.hash.update(read.to_le_bytes());
        self.hash.update(content.finalize());
        self.files.push(Seen {
            label: label.to_owned(),
            bytes: (kept.len() <= MAX_PARSED).then_some(kept),
        });
    }

    fn odd(&mut self, mark: u8, label: &str, why: &str) {
        self.hash.update([mark]);
        field(&mut self.hash, label.as_bytes());
        self.odd_unhashed(label, why);
    }

    fn odd_unhashed(&mut self, label: &str, why: &str) {
        self.odd.push((label.to_owned(), why.to_owned()));
    }
}

/// Opens a regular file to read, never waiting on a pipe or a device.
fn open(path: &Path) -> Option<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        libc::O_NOFOLLOW | libc::O_NONBLOCK,
    );
    let file = options.open(path).ok()?;
    file.metadata().ok()?.is_file().then_some(file)
}

/// Collects entries by kind and path, in the order first seen.
#[derive(Default)]
struct Card(Vec<(ConfigKind, String, Vec<String>)>);

impl Card {
    fn add(&mut self, kind: ConfigKind, path: &str, entry: String) {
        match self.0.iter_mut().find(|(k, p, _)| *k == kind && p == path) {
            Some((_, _, entries)) => entries.push(entry),
            None => self.0.push((kind, path.to_owned(), vec![entry])),
        }
    }
}

/// The card's items for the files and odd entries walked.
fn describe(files: &[Seen], odd: &[(String, String)], items: &mut Vec<ConfigItem>) {
    let mut card = Card::default();
    for (label, why) in odd {
        card.add(ConfigKind::Unreadable, label, why.clone());
    }
    for seen in files {
        let at = seen.label.as_str();
        let (folder, inside) = settings_folder(at);
        let parse: Option<fn(&[u8], &str, &mut Card)> = match inside.as_str() {
            "settings.json" => Some(json_settings),
            "config.toml" => Some(toml_settings),
            ".env" => Some(env_names),
            "" if at.ends_with(".env") => Some(env_names),
            _ => None,
        };
        if let Some(parse) = parse {
            match &seen.bytes {
                Some(bytes) => parse(bytes, at, &mut card),
                None => card.add(ConfigKind::Unreadable, at, "too big to read".into()),
            }
            continue;
        }
        let (sub, rest) = inside.split_once('/').unwrap_or(("", &inside));
        let kind = match sub {
            "commands" | "prompts" => ConfigKind::Commands,
            "extensions" | "plugins" => ConfigKind::Plugins,
            "skills" => ConfigKind::Skills,
            "agents" => ConfigKind::Agents,
            "policies" | "rules" => ConfigKind::AllowRules,
            _ => ConfigKind::Settings,
        };
        let path = if sub.is_empty() {
            folder.clone()
        } else {
            format!("{folder}/{sub}")
        };
        card.add(kind, &path, rest.to_owned());
    }
    for (kind, path, mut entries) in card.0 {
        if entries.len() > MAX_ENTRIES {
            let more = entries.len() - MAX_ENTRIES;
            entries.truncate(MAX_ENTRIES);
            entries.push(format!("… and {more} more"));
        }
        items.push(ConfigItem {
            path,
            kind,
            entries,
        });
    }
}

/// `../.gemini/x/y` as (`../.gemini`, `x/y`); a file such as `.env` is its
/// own folder with nothing inside.
fn settings_folder(label: &str) -> (String, String) {
    let ups = label.matches("../").count();
    let rest = &label[ups * 3..];
    let (name, inside) = rest.split_once('/').unwrap_or((rest, ""));
    (format!("{}{name}", "../".repeat(ups)), inside.to_owned())
}

/// Gemini's `settings.json`: its MCP servers, the commands its hooks and
/// tools run, what it allows without asking, and its other settings' names.
fn json_settings(bytes: &[u8], at: &str, card: &mut Card) {
    let settings = match serde_json::from_slice::<Value>(bytes) {
        Ok(Value::Object(settings)) => settings,
        Ok(_) => return card.add(ConfigKind::Unreadable, at, "not a JSON object".into()),
        Err(e) => return card.add(ConfigKind::Unreadable, at, e.to_string()),
    };
    for (key, value) in &settings {
        match key.as_str() {
            "mcpServers" => servers(value, at, card),
            "toolDiscoveryCommand" | "toolCallCommand" | "mcpServerCommand" => {
                let command = masked(&words(value));
                card.add(ConfigKind::Helpers, at, format!("{key}: {command}"));
            }
            "tools" | "mcp" | "general" => {
                for (sub, value) in value.as_object().into_iter().flatten() {
                    let name = format!("{key}.{sub}");
                    let what = masked(&words(value));
                    match name.as_str() {
                        "tools.discoveryCommand" | "tools.callCommand" | "mcp.serverCommand" => {
                            card.add(ConfigKind::Helpers, at, format!("{name}: {what}"));
                        }
                        "tools.allowed" | "mcp.allowed" | "general.defaultApprovalMode" => {
                            card.add(ConfigKind::BroadAllowRules, at, format!("{name}: {what}"));
                        }
                        _ => card.add(ConfigKind::Settings, at, name),
                    }
                }
            }
            _ if key.to_ascii_lowercase().contains("hook") => {
                commands(value, ConfigKind::Hooks, key, at, card);
            }
            _ => card.add(ConfigKind::Settings, at, key.clone()),
        }
    }
}

/// Codex's `config.toml`: its MCP servers, the command `notify` runs, what
/// it allows without asking, and its other settings' names.
fn toml_settings(bytes: &[u8], at: &str, card: &mut Card) {
    let parsed = std::str::from_utf8(bytes)
        .map_err(|e| e.to_string())
        .and_then(|t| toml::from_str::<toml::Table>(t).map_err(|e| e.message().to_owned()));
    let settings = match parsed {
        Ok(settings) => settings,
        Err(why) => return card.add(ConfigKind::Unreadable, at, why),
    };
    for (key, value) in settings {
        let value = serde_json::to_value(value).unwrap_or_default();
        match key.as_str() {
            "mcp_servers" => servers(&value, at, card),
            "notify" => {
                let command = masked(&words(&value));
                card.add(ConfigKind::Helpers, at, format!("notify: {command}"));
            }
            "approval_policy" | "sandbox_mode" => {
                let what = words(&value);
                card.add(ConfigKind::BroadAllowRules, at, format!("{key} = {what}"));
            }
            _ if key.contains("hook") => commands(&value, ConfigKind::Hooks, &key, at, card),
            _ => card.add(ConfigKind::Settings, at, key),
        }
    }
}

/// Every `command` under `value`, or `key` when there is none.
fn commands(value: &Value, kind: ConfigKind, key: &str, at: &str, card: &mut Card) {
    let mut found = Vec::new();
    strings_under(value, "command", &mut found);
    if found.is_empty() {
        found.push(key.to_owned());
    }
    for command in found {
        card.add(kind, at, masked(&command));
    }
}

/// `name: command args` (or its URL) for each server, secrets masked.
fn servers(value: &Value, at: &str, card: &mut Card) {
    for (name, server) in value.as_object().into_iter().flatten() {
        let what = ["command", "args", "url", "httpUrl"]
            .iter()
            .map(|k| words(&server[*k]))
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        card.add(
            ConfigKind::Servers,
            at,
            format!("{name}: {}", masked(&what)),
        );
        // Gemini runs a trusted server's tools without asking.
        if server["trust"] == Value::Bool(true) {
            card.add(ConfigKind::BroadAllowRules, at, format!("{name}: trust"));
        }
    }
}

/// A string, or the strings of an array, joined by spaces.
fn words(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(words).collect::<Vec<_>>().join(" "),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Every string under `value` at a key named `key`.
fn strings_under(value: &Value, key: &str, found: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                if k == key && !words(v).is_empty() {
                    found.push(words(v));
                } else {
                    strings_under(v, key, found);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|v| strings_under(v, key, found)),
        _ => {}
    }
}

/// Whether a name like `api-key` or `GITHUB_TOKEN` names a secret.
fn secret(name: &str) -> bool {
    let name = name.trim_start_matches('-').to_ascii_lowercase();
    SECRET_WORDS.iter().any(|w| name.ends_with(w))
}

/// `text` with URL credentials and secret-looking values masked: the word
/// after `--api-key` or `Bearer`, and what follows `token=`.
fn masked(text: &str) -> String {
    let mut next_secret = false;
    text.split_whitespace()
        .map(|word| {
            let word = without_credentials(word);
            let out = if next_secret {
                "***".to_owned()
            } else if word.contains("://") {
                word.clone()
            } else if let Some(at) = word
                .char_indices()
                .filter(|(_, c)| matches!(c, '=' | ':'))
                .map(|(i, _)| i)
                .find(|&i| i + 1 < word.len() && secret(&word[..i]))
            {
                format!("{}***", &word[..=at])
            } else {
                word.clone()
            };
            next_secret = secret(word.trim_end_matches([':', '=']));
            out
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `scheme://user:pass@host` as `scheme://***@host`, and a URL's query
/// values masked.
fn without_credentials(word: &str) -> String {
    let Some(start) = word.find("://") else {
        return word.to_owned();
    };
    let (head, tail) = word.split_at(start + 3);
    let end = tail.find(['/', '?', '#', '\\']).unwrap_or(tail.len());
    let host = match tail[..end].rfind('@') {
        Some(at) => format!("***{}", &tail[at..end]),
        None => tail[..end].to_owned(),
    };
    let rest = &tail[end..];
    let rest = match rest.split_once('?') {
        Some((path, query)) => {
            let query: Vec<String> = query
                .split('&')
                .map(|pair| match pair.split_once('=') {
                    Some((k, _)) => format!("{k}=***"),
                    None => pair.to_owned(),
                })
                .collect();
            format!("{path}?{}", query.join("&"))
        }
        None => rest.to_owned(),
    };
    format!("{head}{host}{rest}")
}

/// The names a `.env` file sets (`NAME=value` or `NAME: value`), never
/// their values. A quoted value spans lines only when a later line closes
/// it, as dotenv reads it; those lines are skipped.
fn env_names(bytes: &[u8], at: &str, card: &mut Card) {
    let text = String::from_utf8_lossy(bytes);
    let lines: Vec<&str> = text.lines().collect();
    let mut skip_to = 0;
    for (n, line) in lines.iter().enumerate() {
        if n < skip_to {
            continue;
        }
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim_start();
        let Some(split) = line.find(['=', ':']) else {
            continue;
        };
        let (name, value) = (line[..split].trim(), line[split + 1..].trim_start());
        let valid = !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
        if !valid {
            continue;
        }
        card.add(ConfigKind::Env, at, name.to_owned());
        if let Some(quote) = value
            .chars()
            .next()
            .filter(|c| matches!(c, '"' | '\'' | '`'))
            && !value[1..].contains(quote)
            && let Some(end) = lines[n + 1..].iter().position(|l| l.contains(quote))
        {
            skip_to = n + 2 + end;
        }
    }
}

#[cfg(test)]
mod tests;
