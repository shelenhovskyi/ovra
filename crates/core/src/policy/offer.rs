//! What "Always allow" offers on an approval (ADR 0019, redesign spec
//! C.6): the exact rule, a prefix rule the core builds (never the UI), or
//! why neither is offered. Commands that install, change data, reach the
//! network, take code, write git state, delete or carry a secret are never
//! offered, in either form.

use std::path::Path;

use crate::protocol::agents::{SandboxReport, ToolCall, ToolKind};
use crate::protocol::permissions::AlwaysRefused;
use crate::protocol::policy::{Policy, PolicyAction, PolicyRule};

/// What an approval offers to always allow.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Offer {
    /// The narrowest rule ([`super::always_rule`]).
    pub(crate) exact: Option<PolicyRule>,
    /// A `Bash` rule for every command that starts like this one, or a
    /// rule for every tool of an MCP tool's server.
    pub(crate) prefix: Option<PolicyRule>,
    /// Why a command gets neither.
    pub(crate) refused: Option<AlwaysRefused>,
    /// The rules count only once the project's saved answers are on.
    pub(crate) needs_saved_answers: bool,
}

impl From<Option<PolicyRule>> for Offer {
    fn from(exact: Option<PolicyRule>) -> Self {
        Self {
            exact,
            ..Self::default()
        }
    }
}

/// What "Always allow" offers for a call no project rule decided.
pub(crate) fn offer(
    policy: &Policy,
    tool: &str,
    call: &ToolCall,
    work_dir: &Path,
    sandbox: Option<&SandboxReport>,
) -> Offer {
    if !super::counts_auto(policy, sandbox) {
        // What saved answers would offer, for "Turn on saved answers and
        // allow": no sandbox contains this session and they are off.
        let mut on = policy.clone();
        on.saved_answers = Some(true);
        let offer = offer(&on, tool, call, work_dir, sandbox);
        return Offer {
            needs_saved_answers: offer.exact.is_some(),
            ..offer
        };
    }
    if tool == "Bash"
        && call.kind == ToolKind::Execute
        && let Some(command) = call.command.as_deref()
        && let Some(why) = refused(command)
    {
        return Offer {
            refused: Some(why),
            ..Offer::default()
        };
    }
    let exact = super::always_rule(policy, tool, call, work_dir, sandbox);
    let prefix = exact
        .as_ref()
        .and_then(|r| match super::mcp_server(&r.tool) {
            // Every tool of the MCP server, as Claude writes it (`mcp__xcode`).
            Some(server) => Some(PolicyRule {
                tool: format!("mcp__{server}"),
                ..r.clone()
            }),
            None if r.tool == "Bash" => prefix_rule(call, work_dir),
            None => None,
        });
    Offer {
        exact,
        prefix,
        refused: None,
        needs_saved_answers: false,
    }
}

/// The program and the word right after it (`cargo test` for
/// `cargo test -p core`), when that word is a plain subcommand and the
/// command goes on after it. Never the bare program: `Bash(cargo)` would
/// cover `cargo install` (matching refuses that too, [`super::matches`]).
fn prefix_rule(call: &ToolCall, work_dir: &Path) -> Option<PolicyRule> {
    let command = call.command.as_deref()?;
    let words: Vec<&str> = command.split_whitespace().collect();
    let plain = |w: &str| {
        !w.starts_with('-')
            && w.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
    };
    let (first, second) = (*words.first()?, *words.get(1)?);
    if words.len() < 3 || !plain(second) {
        return None;
    }
    // A package manager's prefix only for subcommands that run the
    // project's own checks and scripts: its other subcommands (and their
    // aliases, which no list names in full) may fetch and run packages.
    let manager = super::program(first)
        .iter()
        .any(|n| INSTALLERS.contains(&n.as_str()));
    if manager && !PREFIX_SUBCOMMANDS.contains(&second.to_ascii_lowercase().as_str()) {
        return None;
    }
    let prefix = [first, second];
    let rule = PolicyRule {
        tool: "Bash".to_owned(),
        pattern: Some(prefix.join(" ")),
        action: PolicyAction::Auto,
        exact: false,
        from_approval: true,
        added_ms: None,
    };
    let fits = super::check(&rule).is_ok()
        && super::command_scope(&prefix.join(" ")).is_some()
        && super::matches(&rule, call, work_dir, PolicyAction::Auto);
    fits.then_some(rule)
}

const INSTALLERS: [&str; 30] = [
    "npm", "pnpm", "yarn", "bun", "pip", "pipx", "uv", "poetry", "cargo", "gem", "go", "composer",
    "brew", "apt", "apt-get", "dnf", "yum", "pacman", "apk", "port", "choco", "winget", "bundle",
    "mvn", "gradle", "dotnet", "nix", "conda", "mamba", "deno",
];
/// Subcommands of [`INSTALLERS`] a prefix rule may name.
const PREFIX_SUBCOMMANDS: [&str; 11] = [
    "test",
    "build",
    "check",
    "lint",
    "fmt",
    "clippy",
    "bench",
    "doc",
    "vet",
    "run",
    "typecheck",
];
/// Subcommands of [`INSTALLERS`] that fetch and run a package.
const FETCH_AND_RUN: [&str; 7] = ["exec", "dlx", "x", "create", "init", "binstall", "tool"];
/// Package tools whose `run` and `shell` run a package they fetch.
const RUNS_FETCHED: [&str; 5] = ["pipx", "nix", "conda", "mamba", "uv"];
/// Subcommands that send something out.
const PUBLISHING: [&str; 5] = ["publish", "push", "deploy", "login", "upload"];
/// git flags that write a file or run a program, even on a reading
/// subcommand (spec C.5).
const GIT_WRITE_FLAGS: [&str; 9] = [
    "--config-env",
    "--exec-path",
    "--filters",
    "--output",
    "--ext-diff",
    "--textconv",
    "--open-files-in-pager",
    "-c",
    "-o",
];
const INSTALLING: [&str; 26] = [
    "audit",
    "dedupe",
    "prune",
    "in",
    "ins",
    "inst",
    "instal",
    "isntall",
    "it",
    "cit",
    "install-test",
    "link",
    "ln",
    "up",
    "install",
    "i",
    "add",
    "ci",
    "update",
    "upgrade",
    "uninstall",
    "remove",
    "rm",
    "get",
    "sync",
    "require",
];
const DATA_TOOLS: [&str; 13] = [
    "psql",
    "mysql",
    "sqlite3",
    "mongo",
    "mongosh",
    "redis-cli",
    "terraform",
    "kubectl",
    "helm",
    "docker",
    "podman",
    "dropdb",
    "createdb",
];
const NETWORK_TOOLS: [&str; 18] = [
    "curl", "wget", "nc", "ncat", "netcat", "ssh", "scp", "sftp", "rsync", "ftp", "telnet", "http",
    "https", "gh", "aws", "gcloud", "az", "socat",
];
const DELETERS: [&str; 6] = ["rm", "rmdir", "unlink", "shred", "trash", "del"];
/// Secret names as written without separators (`--api-key`, `ACCESS_KEY`).
const JOINED_SECRETS: [&str; 7] = [
    "apikey",
    "accesskey",
    "privatekey",
    "authtoken",
    "clientsecret",
    "secretkey",
    "sessiontoken",
];
/// Parts of a word (split at `-`, `_`, `=`, `:`, `.`) that name a secret.
const SECRET_WORDS: [&str; 8] = [
    "password",
    "passwd",
    "token",
    "secret",
    "secrets",
    "apikey",
    "credentials",
    "pat",
];

/// Why a command is never always allowed, or `None`.
pub(crate) fn refused(command: &str) -> Option<AlwaysRefused> {
    let words: Vec<String> = command
        .split_whitespace()
        .map(|w| {
            w.chars()
                .filter(|c| !matches!(c, '"' | '\'' | '\\'))
                .collect::<String>()
                .to_ascii_lowercase()
        })
        .collect();
    let first = words.first()?;
    let names = super::program(first);
    let is = |list: &[&str]| names.iter().any(|n| list.contains(&n.as_str()));
    let sub = words.iter().skip(1).find(|w| !w.starts_with('-'));
    // Options may take values before the subcommand (`npm --prefix x
    // install`): every word that is not an option counts.
    // Up to a `--` after the subcommand, past which words go to the
    // script, not the tool; one before it only ends the options.
    let mut subs: Vec<&String> = Vec::new();
    for w in words.iter().skip(1) {
        if w == "--" && !subs.is_empty() {
            break;
        }
        if !w.starts_with('-') {
            subs.push(w);
        }
    }
    let any_sub = |list: &[&str]| subs.iter().any(|w| list.contains(&w.as_str()));
    let secret_word = |w: &String| {
        let joined: String = w.chars().filter(char::is_ascii_alphanumeric).collect();
        w.split(['-', '_', '=', ':', '.'])
            .any(|part| SECRET_WORDS.contains(&part))
            || JOINED_SECRETS.iter().any(|s| joined.contains(s))
    };
    let secret_file = |w: &String| {
        w.split('=')
            .any(|part| crate::context::names_secret(part.trim_start_matches("./")))
    };
    if words.iter().skip(1).any(secret_word) || words.iter().any(secret_file) {
        return Some(AlwaysRefused::Secret);
    }
    if names.iter().any(|n| n == "git") {
        let reads = sub.is_some_and(|s| super::quiet::GIT_READS.contains(&s.as_str()));
        let writes = words.iter().any(|w| {
            let flag = w.split('=').next().unwrap_or_default();
            GIT_WRITE_FLAGS.contains(&flag)
        });
        return (!reads || writes).then_some(AlwaysRefused::GitWrite);
    }
    if is(&super::CODE_TAKERS) || is(&super::RUNNERS) {
        return Some(AlwaysRefused::Interpreter);
    }
    if is(&NETWORK_TOOLS) || words.iter().any(|w| w.contains("://")) {
        return Some(AlwaysRefused::Network);
    }
    if is(&DELETERS) || words.iter().any(|w| w == "-delete") {
        return Some(AlwaysRefused::Deletes);
    }
    let go_fetches = names.iter().any(|n| n == "go")
        && any_sub(&["run"])
        && words.iter().any(|w| w.contains('@'));
    let runs_fetched = (is(&RUNS_FETCHED) && any_sub(&["run", "shell"])) || go_fetches;
    if (is(&INSTALLERS) && any_sub(&FETCH_AND_RUN)) || runs_fetched {
        return Some(AlwaysRefused::Interpreter);
    }
    if any_sub(&PUBLISHING) {
        return Some(AlwaysRefused::Network);
    }
    if is(&INSTALLERS) && any_sub(&INSTALLING) {
        return Some(AlwaysRefused::Installs);
    }
    if is(&DATA_TOOLS)
        || words
            .iter()
            .any(|w| w.contains("migrat") || w.starts_with("db:"))
    {
        return Some(AlwaysRefused::ChangesData);
    }
    None
}

#[cfg(test)]
mod tests;
