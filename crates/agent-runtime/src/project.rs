//! What a project's own Claude configuration would load once the user trusts
//! the project: `--setting-sources project,local` reads `.claude/settings.json`
//! and `.claude/settings.local.json`, and project agents, commands and skills
//! come with them. `CLAUDE.md` loads either way. `.mcp.json` is part of
//! what the person trusts: trusting turns its servers on, each pinned as it
//! was then, and Ovra passes them itself (`--strict-mcp-config`,
//! `docs/specs/project-mcp.md`, [`crate::launch::with_servers`]).

use std::path::{Path, PathBuf};

use ovra_core::protocol::agents::{ConfigItem, ConfigKind, ProjectAgentConfig};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

const SETTINGS: [&str; 2] = [".claude/settings.json", LOCAL];
/// The person's own settings for the repository: Claude reads the one in
/// the main checkout for every worktree of it ([`file`]).
const LOCAL: &str = ".claude/settings.local.json";
/// The project's tool servers: trusting the project turns them on.
const MCP: &str = ".mcp.json";
/// Settings that name a command Claude runs.
const HELPERS: [&str; 7] = [
    "apiKeyHelper",
    "awsAuthRefresh",
    "awsCredentialExport",
    "gcpAuthRefresh",
    "otelHeadersHelper",
    "statusLine",
    "fileSuggestion",
];
const PLUGINS: [&str; 2] = ["enabledPlugins", "extraKnownMarketplaces"];
/// Bigger settings files are not shown, only reported.
const MAX_SETTINGS_BYTES: u64 = 1 << 20;
/// Files bigger than this are fingerprinted by size and time only.
const MAX_HASHED_BYTES: u64 = 8 << 20;
// Small in tests, so the cap is reached without writing 10,000 files.
const MAX_HASHED_FILES: usize = if cfg!(test) { 64 } else { 10_000 };
/// Folder depth walked under `.claude/skills` and the others.
const MAX_DEPTH: usize = 8;
/// Entries listed per item; the rest are counted.
const MAX_ENTRIES: usize = 50;
/// The project's agent templates (ADR 0033): they steer the task's parts,
/// so they are trusted with the rest.
const OVRA_AGENTS: &str = ".ovra/agents";

pub(crate) fn inspect(root: &Path) -> ProjectAgentConfig {
    ProjectAgentConfig {
        fingerprint: fingerprint(root),
        items: items(root),
    }
}

fn items(root: &Path) -> Vec<ConfigItem> {
    let mut items = Vec::new();
    for path in SETTINGS {
        let file = file(root, path);
        if file.symlink_metadata().is_ok() {
            settings(path, &file, &mut items);
        }
    }
    let mcp = root.join(MCP);
    if mcp.symlink_metadata().is_ok() {
        servers(&mcp, &mut items);
    }
    let claude = root.join(".claude");
    for (dir, kind) in [
        ("agents", ConfigKind::Agents),
        ("commands", ConfigKind::Commands),
    ] {
        let mut names = Vec::new();
        markdown(&claude.join(dir), "", &mut names);
        push(&mut items, &format!(".claude/{dir}"), kind, names);
    }
    let skills = std::fs::read_dir(claude.join("skills"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join("SKILL.md").is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    push(&mut items, ".claude/skills", ConfigKind::Skills, skills);
    let mut templates = Vec::new();
    markdown(&root.join(OVRA_AGENTS), "", &mut templates);
    push(&mut items, OVRA_AGENTS, ConfigKind::Agents, templates);
    items
}

/// SHA-256 over the path and bytes of every file that would load: the
/// settings files, `.mcp.json` and everything under the agent, command and skill
/// folders (skills can carry scripts), and the project's agent templates. Symlinked folders are not followed.
fn fingerprint(root: &Path) -> String {
    let fixed: Vec<String> = SETTINGS
        .into_iter()
        .chain([MCP])
        .map(str::to_owned)
        .collect();
    let mut files = Vec::new();
    for dir in ["agents", "commands", "skills"] {
        let prefix = format!(".claude/{dir}");
        walk(&root.join(&prefix), &prefix, 0, &mut files);
    }
    walk(&root.join(OVRA_AGENTS), OVRA_AGENTS, 0, &mut files);
    // Only the walked files are cut: the settings files and `.mcp.json`
    // are always hashed, however many skills come before them.
    files.sort();
    files.truncate(MAX_HASHED_FILES - fixed.len());
    files.extend(fixed);
    files.sort();
    let mut hash = Sha256::new();
    // Each field is length-prefixed, so a file's content can never pass
    // for another file's path and content.
    hash.update(b"ovra-project-config-v2\0");
    let field = |hash: &mut Sha256, bytes: &[u8]| {
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    };
    for path in files {
        let file = file(root, &path);
        let Ok(meta) = file.metadata() else { continue };
        field(&mut hash, path.as_bytes());
        match (meta.len() <= MAX_HASHED_BYTES)
            .then(|| std::fs::read(&file).ok())
            .flatten()
        {
            Some(bytes) => {
                hash.update(b"c");
                field(&mut hash, &bytes);
            }
            // Too big or unreadable: its size and time still change with it.
            None => {
                hash.update(b"s");
                let stamp = format!("{}:{:?}", meta.len(), meta.modified().ok());
                field(&mut hash, stamp.as_bytes());
            }
        }
    }
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Where Claude reads the project file `path` of a session in `root`:
/// `.claude/settings.local.json` from the main checkout when `root` is a
/// git worktree of it (Claude Code 2.1.211 and later; on Windows it stays
/// with the worktree), so a task's copy loads, and is trusted with, the
/// person's local settings as the project does. Every other file from
/// `root`.
fn file(root: &Path, path: &str) -> PathBuf {
    if path == LOCAL
        && !cfg!(windows)
        && let Some(main) = main_checkout(root)
    {
        return main.join(path);
    }
    root.join(path)
}

/// The main checkout of the git worktree at `root`: its `.git` file
/// names `<main>/.git/worktrees/<name>`, and that folder names `root`
/// back (`gitdir`) and `<main>/.git` as the repository (`commondir`, which
/// `git worktree add` always writes), as git finds them. Anything else is no worktree Ovra trusts this way: a
/// `.git` file an agent rewrote must not choose which settings load.
fn main_checkout(root: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(root.join(".git")).ok()?;
    let gitdir = absolute(root, text.trim().strip_prefix("gitdir:")?.trim());
    let worktrees = gitdir.parent()?;
    let git = worktrees.parent()?;
    if worktrees.file_name()? != "worktrees" || git.file_name()? != ".git" {
        return None;
    }
    let back = std::fs::read_to_string(gitdir.join("gitdir")).ok()?;
    if !same_file(&absolute(&gitdir, back.trim()), &root.join(".git")) {
        return None;
    }
    let common = std::fs::read_to_string(gitdir.join("commondir")).ok()?;
    if !same_file(&absolute(&gitdir, common.trim()), git) {
        return None;
    }
    git.parent().map(Path::to_path_buf)
}

/// `path` as written, from `base` when relative.
fn absolute(base: &Path, path: &str) -> PathBuf {
    let path = PathBuf::from(path);
    if path.is_absolute() {
        path
    } else {
        base.join(path)
    }
}

/// Whether two paths name one file or folder on disk.
fn same_file(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Every file under `dir` as `prefix/...`, without following symlinked folders.
fn walk(dir: &Path, prefix: &str, depth: usize, files: &mut Vec<String>) {
    if depth > MAX_DEPTH || files.len() > MAX_HASHED_FILES {
        return;
    }
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = format!("{prefix}/{}", entry.file_name().to_string_lossy());
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => walk(&entry.path(), &name, depth + 1, files),
            Ok(_) => files.push(name),
            Err(_) => {}
        }
    }
}

fn push(items: &mut Vec<ConfigItem>, path: &str, kind: ConfigKind, mut entries: Vec<String>) {
    if entries.is_empty() {
        return;
    }
    entries.sort();
    if entries.len() > MAX_ENTRIES {
        let more = entries.len() - MAX_ENTRIES;
        entries.truncate(MAX_ENTRIES);
        entries.push(format!("… and {more} more"));
    }
    items.push(ConfigItem {
        path: path.to_owned(),
        kind,
        entries,
    });
}

/// `.md` files under `dir`, as `sub/name` without the extension.
fn markdown(dir: &Path, prefix: &str, names: &mut Vec<String>) {
    if prefix.matches('/').count() > MAX_DEPTH {
        return;
    }
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            markdown(&entry.path(), &format!("{prefix}{name}/"), names);
        } else if let Some(stem) = name.strip_suffix(".md") {
            names.push(format!("{prefix}{stem}"));
        }
    }
}

fn settings(path: &str, file: &Path, items: &mut Vec<ConfigItem>) {
    let unreadable = |items: &mut Vec<ConfigItem>, why: String| {
        push(items, path, ConfigKind::Unreadable, vec![why]);
    };
    match file.metadata() {
        Ok(meta) if meta.len() > MAX_SETTINGS_BYTES => {
            return unreadable(items, format!("larger than {MAX_SETTINGS_BYTES} bytes"));
        }
        Ok(_) => {}
        Err(e) => return unreadable(items, e.to_string()),
    }
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) => return unreadable(items, e.to_string()),
    };
    let object = match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(object)) => object,
        Ok(_) => return unreadable(items, "not a JSON object".to_owned()),
        Err(e) => return unreadable(items, e.to_string()),
    };
    let mut other = Vec::new();
    for (key, value) in &object {
        match key.as_str() {
            "$schema" => {}
            "hooks" => push(items, path, ConfigKind::Hooks, hooks(value)),
            "env" => push(items, path, ConfigKind::Env, env(value)),
            "permissions" => {
                let Some(permissions) = value.as_object() else {
                    other.push(key.clone());
                    continue;
                };
                let allow = permissions.get("allow").map(strings).unwrap_or_default();
                let (broad, narrow) = allow.into_iter().partition(|rule| broad(rule));
                push(items, path, ConfigKind::BroadAllowRules, broad);
                push(items, path, ConfigKind::AllowRules, narrow);
                other.extend(
                    permissions
                        .iter()
                        .filter(|(k, _)| *k != "allow")
                        .map(|(k, v)| format!("permissions.{k}: {}", short(v))),
                );
            }
            key if HELPERS.contains(&key) => {}
            key if PLUGINS.contains(&key) => {}
            _ => other.push(format!("{key}: {}", short(value))),
        }
    }
    let helpers = HELPERS
        .iter()
        .filter_map(|k| object.get(*k).map(|v| format!("{k}: {}", command(v))))
        .collect();
    push(items, path, ConfigKind::Helpers, helpers);
    let plugins = PLUGINS
        .iter()
        .filter_map(|k| object.get(*k))
        .flat_map(keys)
        .collect();
    push(items, path, ConfigKind::Plugins, plugins);
    push(items, path, ConfigKind::Settings, other);
}

/// Programs that run whatever they are given, or launch another program.
const INTERPRETERS: [&str; 46] = [
    "sh",
    "bash",
    "zsh",
    "fish",
    "ksh",
    "dash",
    "csh",
    "tcsh",
    "pwsh",
    "powershell",
    "cmd",
    "python",
    "python3",
    "py",
    "node",
    "npx",
    "pnpx",
    "bunx",
    "bun",
    "deno",
    "uv",
    "uvx",
    "perl",
    "ruby",
    "php",
    "java",
    "lua",
    "eval",
    "env",
    "sudo",
    "doas",
    "xargs",
    "osascript",
    "nohup",
    "timeout",
    "nice",
    "command",
    "exec",
    "source",
    "busybox",
    "find",
    "awk",
    "sed",
    "make",
    "docker",
    "podman",
];

/// Programs that reach the network or the rest of the machine whatever the
/// project is: they send data out, delete, move or overwrite anywhere.
const REACH: [&str; 22] = [
    "curl", "wget", "ssh", "scp", "sftp", "rsync", "nc", "ncat", "netcat", "telnet", "ftp", "gh",
    "kubectl", "rm", "dd", "chmod", "chown", "open", "cp", "mv", "tee", "ln",
];

/// Programs whose subcommands can run anything or publish (`npm exec`,
/// `git push`, `git -c core.sshCommand=…`): broad unless the rule names
/// one of the everyday subcommands listed with them.
const SUBCOMMANDS: [(&str, &[&str]); 7] = [
    (
        "git",
        &[
            "status",
            "diff",
            "log",
            "show",
            "add",
            "commit",
            "branch",
            "checkout",
            "switch",
            "restore",
            "stash",
            "merge",
            "blame",
            "rev-parse",
            "ls-files",
            "tag",
        ],
    ),
    ("npm", NODE_SAFE),
    ("pnpm", NODE_SAFE),
    ("yarn", NODE_SAFE),
    (
        "cargo",
        &[
            "build", "test", "check", "clippy", "fmt", "run", "doc", "bench", "tree", "metadata",
            "nextest",
        ],
    ),
    ("twine", &[]),
    ("gem", &[]),
];
/// Package-manager subcommands that run the project's own scripts only.
const NODE_SAFE: &[&str] = &[
    "test",
    "run",
    "ls",
    "list",
    "outdated",
    "audit",
    "why",
    "view",
    "info",
    "build",
    "lint",
    "typecheck",
    "check",
    "format",
    "fmt",
    "start",
    "dev",
];

/// PowerShell commands (compared in lower case) that run code, fetch,
/// start programs or delete.
const POWERSHELL: [&str; 25] = [
    "iex",
    "invoke-expression",
    "iwr",
    "invoke-webrequest",
    "irm",
    "invoke-restmethod",
    "start-process",
    "saps",
    "remove-item",
    "ri",
    "del",
    "rd",
    "invoke-command",
    "icm",
    "set-executionpolicy",
    "invoke-item",
    "set-content",
    "out-file",
    "copy-item",
    "move-item",
    "rmdir",
    "erase",
    "add-type",
    "start-job",
    "new-item",
];

/// Tools whose rule spec is a path.
const PATH_TOOLS: [&str; 4] = ["Edit", "Write", "MultiEdit", "NotebookEdit"];
const READ_TOOLS: [&str; 4] = ["Read", "Glob", "Grep", "LS"];

/// Whether an allow rule lets a whole tool through, any command, or reaches
/// past the project: a bare tool name (`Bash`, `Edit`, `mcp__server`), a
/// spec of only wildcards (`Bash(*)`, `Write(**)`, `Edit(//**)`), a shell
/// command that starts an interpreter or launcher (`Bash(python:*)`,
/// `Bash(sh -c *)`), reaches the network, publishes or deletes
/// (`Bash(curl:*)`, `Bash(git push:*)`, `Bash(rm:*)`), a program named by
/// a wildcard (`Bash(py*)`), or a path outside the project, read or
/// written (`Edit(~/.bashrc)`, `Read(~/.ssh/**)`, `Edit(../x)`). Reading
/// inside the project is left out: it changes nothing.
fn broad(rule: &str) -> bool {
    let (tool, spec) = match rule.split_once('(') {
        Some((tool, rest)) => (tool.trim(), rest.strip_suffix(')').map(str::trim)),
        None => (rule.trim(), None),
    };
    if READ_TOOLS.contains(&tool) {
        return spec.is_some_and(outside);
    }
    if tool == "TodoWrite" {
        return false;
    }
    let Some(spec) = spec else { return true };
    if spec
        .chars()
        .all(|c| matches!(c, '*' | '/' | '.' | '~' | ':' | ' '))
    {
        return true;
    }
    if PATH_TOOLS.contains(&tool) {
        return outside(spec);
    }
    if tool == "WebFetch" {
        // `domain:*` or `domain:*.com` is any site.
        return spec
            .strip_prefix("domain:")
            .is_some_and(|domain| domain.trim().starts_with('*'));
    }
    if tool != "Bash" && tool != "PowerShell" {
        return false;
    }
    command_reaches(spec)
}

/// Whether a shell rule's command runs anything, reaches out or publishes.
fn command_reaches(spec: &str) -> bool {
    // `curl:*` is `curl *`, but `C:\x` keeps its drive letter.
    let bytes = spec.as_bytes();
    let spaced: String = spec
        .char_indices()
        .map(|(i, c)| {
            let drive = i > 0
                && bytes[i - 1].is_ascii_alphabetic()
                && (i == 1 || bytes[i - 2].is_ascii_whitespace())
                && matches!(bytes.get(i + 1), Some(b'\\' | b'/'));
            if c == ':' && !drive { ' ' } else { c }
        })
        .collect();
    let mut words = spaced.split_whitespace();
    let first = words.next().unwrap_or_default();
    // `PATH=./bin git …` or `LD_PRELOAD=./x.so ls` runs what the project chose.
    if first.contains('=') && !first.starts_with('=') {
        return true;
    }
    // `"curl"` is curl; `c''url` or `c\\url` could be anything.
    let first = first.trim_matches(['"', '\'']);
    let windows_path = first.starts_with("\\\\") || first.as_bytes().get(1) == Some(&b':');
    if first.contains(['"', '\'']) || (first.contains('\\') && !windows_path) {
        return true;
    }
    // A wildcard in the program's name could be any program.
    if first.contains(['*', '?', '[', '{', '$', '`']) {
        return true;
    }
    // `/usr/bin/curl`, `C:\Windows\curl.exe` and `Curl` are curl.
    let program = first
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_lowercase();
    let program = [".exe", ".cmd", ".bat", ".ps1"]
        .iter()
        .find_map(|ext| program.strip_suffix(ext))
        .unwrap_or(&program);
    let next = words.next().unwrap_or_default().trim_end_matches('*');
    // `python3.12` and `node20` are python and node.
    let base = program.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    let unlisted = SUBCOMMANDS
        .iter()
        .find(|(name, _)| *name == program)
        // `Bash(npm:*)`, `npm exec`, `git -c …`: not an everyday subcommand.
        .is_some_and(|(_, safe)| !safe.contains(&next));
    // `git log:*` can add `--output=<anywhere>`; these take no such flag.
    let open_git = program == "git"
        && spec.contains('*')
        && !["status", "rev-parse", "ls-files", "branch", "tag"].contains(&next);
    [program, base].iter().any(|name| {
        INTERPRETERS.contains(name) || REACH.contains(name) || POWERSHELL.contains(name)
    }) || unlisted
        || open_git
}

/// Whether a path rule names something outside the project: absolute
/// (`//etc`, `C:`), in the home folder (`~`), up from it (`..`), or a path
/// part whose brace or class pattern could spell `..` (`{..,src}`; not
/// `*.{ts,svelte}`). In Claude's rules `/x` is relative to the settings
/// file, so it stays inside.
fn outside(spec: &str) -> bool {
    let spec = spec.trim();
    spec.starts_with("//")
        || spec.starts_with('~')
        || spec.starts_with('\\')
        || spec.starts_with('$')
        || spec.as_bytes().get(1) == Some(&b':')
        || spec.split(['/', '\\']).any(|part| part == "..")
        || (spec.contains("..") && spec.contains(['{', '[']))
        || spec.split(['/', '\\']).any(|part| {
            part.contains(['{', '[']) && (part.contains("..") || part.starts_with(['.', '{', '[']))
        })
}

/// Names that look like they hold a secret: their values are not shown.
const SECRET: [&str; 14] = [
    "KEY",
    "TOKEN",
    "SECRET",
    "PASS",
    "PWD",
    "CREDENTIAL",
    "AUTH",
    "COOKIE",
    "SESSION",
    "PRIVATE",
    "HEADER",
    "DSN",
    "CERT",
    "SIGN",
];

/// Words after which a value holds a secret, whatever the variable's name.
const SECRET_WORDS: [&str; 4] = ["bearer", "basic", "token", "authorization"];

/// `NAME = value` for every variable, so a changed value shows as a change.
/// Secret-looking values are masked down to a short digest that still
/// changes with them, and credentials in a URL are masked; a value cut for
/// length carries the digest of the whole, so a change at its end shows.
fn env(value: &Value) -> Vec<String> {
    let Some(vars) = value.as_object() else {
        return vec![short(value)];
    };
    vars.iter()
        .map(|(name, value)| {
            let text = value
                .as_str()
                .map_or_else(|| value.to_string(), str::to_owned);
            let upper = name.to_uppercase();
            // `GH_PAT` is a token; `PATH` is not.
            if SECRET.iter().any(|s| upper.contains(s)) || upper.ends_with("_PAT") {
                return format!("{name} = (hidden, #{})", digest(name, &text));
            }
            format!("{name} = {}", masked(name, &text))
        })
        .collect()
}

/// `text` on one line with credentials and secret words masked, cut at 100
/// characters; masked or cut, it ends in the digest of the whole, so any
/// change still shows.
fn masked(name: &str, text: &str) -> String {
    let shown = without_secret_words(&without_credentials(text));
    let whole = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let tag = || format!(" #{}", digest(name, text));
    match shown.char_indices().nth(100) {
        Some((cut, _)) => format!("{}…{}", &shown[..cut], tag()),
        None if shown != whole => format!("{shown}{}", tag()),
        None => shown,
    }
}

/// `name: what it runs or reaches` for every server of `.mcp.json`, read
/// as Ovra reads it to turn the servers on: a stdio server's command with
/// its arguments and `env`, a remote one's URL and header names. Secrets
/// are masked (a `--token value` argument, a URL's credentials and query)
/// and the line then ends in a digest of the whole definition, so any
/// change still shows. Every server is listed, uncapped: trusting turns on
/// each one listed. A file Ovra cannot read is reported as unreadable.
fn servers(file: &Path, items: &mut Vec<ConfigItem>) {
    let unreadable = |items: &mut Vec<ConfigItem>, why: String| {
        push(items, MCP, ConfigKind::Unreadable, vec![why]);
    };
    match file.metadata() {
        Ok(meta) if meta.len() > MAX_SETTINGS_BYTES => {
            return unreadable(items, format!("larger than {MAX_SETTINGS_BYTES} bytes"));
        }
        Ok(_) => {}
        Err(e) => return unreadable(items, e.to_string()),
    }
    let json = match std::fs::read_to_string(file) {
        Ok(text) => serde_json::from_str::<Value>(&text),
        Err(e) => return unreadable(items, e.to_string()),
    };
    let servers = match json {
        Ok(Value::Object(mut json)) => json.remove("mcpServers"),
        Ok(_) => return unreadable(items, "not a JSON object".to_owned()),
        Err(e) => return unreadable(items, e.to_string()),
    };
    let servers = match servers {
        Some(Value::Object(servers)) => servers,
        None => return,
        Some(_) => return unreadable(items, "mcpServers is not an object".to_owned()),
    };
    let mut entries: Vec<String> = servers
        .iter()
        // A name Ovra never gives agents is quoted, so it cannot pass for
        // another server's line (`"docs: x"` for `docs`).
        .map(|(name, server)| {
            let plain = !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
            let shown = match plain {
                true => name.clone(),
                false => Value::String(name.clone()).to_string(),
            };
            format!("{shown}: {}", server_line(name, server))
        })
        .collect();
    if entries.is_empty() {
        return;
    }
    entries.sort();
    items.push(ConfigItem {
        path: MCP.to_owned(),
        kind: ConfigKind::Servers,
        entries,
    });
}

/// What one server runs or reaches, as Ovra's core tells stdio from remote:
/// stdio without a `type` when there is a `command`, or with `"stdio"`.
fn server_line(name: &str, server: &Value) -> String {
    let text = |key: &str| server.get(key).and_then(Value::as_str);
    let stdio = match server.get("type") {
        None => server.get("command").is_some(),
        Some(kind) => kind.as_str() == Some("stdio"),
    };
    let remote = matches!(text("type"), Some("http" | "sse")) || server.get("type").is_none();
    let (line, hid) = if stdio {
        let mut words =
            vec![text("command").map_or_else(|| short(&server["command"]), str::to_owned)];
        words.extend(strings(server.get("args").unwrap_or(&Value::Null)));
        let (mut line, mut hid) = without_secret_args(&words);
        if let Some(vars) = server
            .get("env")
            .filter(|v| v.as_object().is_none_or(|m| !m.is_empty()))
        {
            line = format!("{line} · env {}", env(vars).join(", "));
            hid = true;
        }
        (line, hid)
    } else if remote && let Some(url) = text("url") {
        let cut = url.split(['?', '#']).next().unwrap_or(url);
        let mut line = without_credentials(cut);
        let mut hid = cut != url || line != cut;
        if cut != url {
            line.push_str("?…");
        }
        if let Some(headers) = server.get("headers") {
            line = format!("{line} · headers {}", keys(headers).join(", "));
            hid = true;
        }
        (line, hid)
    } else {
        // Never runs (the core blocks it): its kind and keys, no values.
        let kind = text("type").map_or_else(|| short(&server["type"]), str::to_owned);
        (format!("{kind} · {}", keys(server).join(", ")), true)
    };
    // Whatever else the definition holds goes to Claude as well: named, and
    // a command-like `headersHelper` shown like a command.
    let shown: &[&str] = match (stdio, remote) {
        (true, _) => &["type", "command", "args", "env"],
        (false, true) => &["type", "url", "headers"],
        (false, false) => &[],
    };
    let mut line = line;
    let mut hid = hid;
    let other: Vec<String> = keys(server)
        .into_iter()
        .filter(|k| !shown.is_empty() && !shown.contains(&k.as_str()))
        .collect();
    if !other.is_empty() {
        hid = true;
        for key in other {
            match server.get(&key).and_then(Value::as_str) {
                Some(value) if key == "headersHelper" => {
                    let words: Vec<String> = value.split_whitespace().map(str::to_owned).collect();
                    line = format!("{line} · {key} {}", without_secret_args(&words).0);
                }
                _ => line = format!("{line} · also {key}"),
            }
        }
    }
    let masked = without_secret_words(&line);
    let hid = hid || masked != line;
    let line = masked;
    match hid {
        true => format!("{line} #{}", digest(name, &server.to_string())),
        false => line,
    }
}

/// Command words with the value after a secret-looking flag (`--token x`,
/// `--api-key=x`) masked; true when something was masked.
fn without_secret_args(words: &[String]) -> (String, bool) {
    let secret = |flag: &str| {
        let upper = flag.trim_start_matches('-').to_uppercase();
        flag.starts_with('-')
            && (SECRET.iter().any(|s| upper.contains(s)) || upper.ends_with("_PAT"))
    };
    let mut hid = false;
    let mut after_flag = false;
    let shown = words
        .iter()
        .map(|word| {
            if after_flag {
                after_flag = false;
                hid = true;
                return "***".to_owned();
            }
            if let Some((flag, _)) = word.split_once('=')
                && secret(flag)
            {
                hid = true;
                return format!("{flag}=***");
            }
            after_flag = secret(word);
            word.clone()
        })
        .collect::<Vec<_>>()
        .join(" ");
    let masked = without_secret_words(&without_credentials(&shown));
    hid |= masked != shown;
    (masked, hid)
}

/// Six hex characters that change with the value, tied to its name and to
/// Ovra so the same secret does not give the same tag elsewhere.
fn digest(name: &str, value: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(b"ovra-env-v1\0");
    hash.update(name.as_bytes());
    hash.update(b"\0");
    hash.update(value.as_bytes());
    hash.finalize()
        .iter()
        .take(3)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The value on one line with the word after `Bearer`, `Basic`, `token` or
/// `Authorization:` masked, and everything else (where a URL points) kept.
fn without_secret_words(text: &str) -> String {
    let mut masked = false;
    text.split_whitespace()
        .map(|word| {
            // ASCII only, so byte positions match `word`.
            let lower = word.to_ascii_lowercase();
            let key = lower.trim_end_matches([':', '=']);
            // `authorization=xyz` inside a word, a URL's query too.
            let inner = SECRET_WORDS
                .iter()
                .flat_map(|w| [format!("{w}="), format!("{w}:")])
                .filter_map(|w| lower.find(&w).map(|at| at + w.len()))
                .filter(|end| *end < word.len())
                .min();
            let out = if masked {
                "***".to_owned()
            } else if let Some(end) = inner {
                format!("{}***", &word[..end])
            } else {
                word.to_owned()
            };
            masked = SECRET_WORDS.contains(&key);
            out
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `scheme://user:pass@host` as `scheme://***@host`, wherever it appears.
/// The host part ends where a URL parser ends it (`/`, `?`, `#`, `\`), so
/// `https://evil.example?@good.example` still shows `evil.example`.
fn without_credentials(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("://") {
        let (head, tail) = rest.split_at(start + 3);
        out.push_str(head);
        let end = tail
            .find(|c: char| matches!(c, '/' | '?' | '#' | '\\') || c.is_whitespace())
            .unwrap_or(tail.len());
        match tail[..end].rfind('@') {
            Some(at) => {
                out.push_str("***");
                out.push_str(&tail[at..end]);
            }
            None => out.push_str(&tail[..end]),
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// `Event (matcher): command` for every hook.
fn hooks(value: &Value) -> Vec<String> {
    let Some(events) = value.as_object() else {
        return vec![short(value)];
    };
    let mut entries = Vec::new();
    for (event, matchers) in events {
        for matcher in matchers.as_array().into_iter().flatten() {
            let on = match matcher.get("matcher").and_then(Value::as_str) {
                Some(m) if !m.is_empty() => format!("{event} ({m})"),
                _ => event.clone(),
            };
            let hooks = matcher.get("hooks").and_then(Value::as_array);
            for hook in hooks.into_iter().flatten() {
                entries.push(format!("{on}: {}", command(hook)));
            }
        }
    }
    entries
}

/// What a hook or helper runs: its command, URL or prompt.
fn command(value: &Value) -> String {
    if let Some(text) = value.as_str() {
        return text.to_owned();
    }
    ["command", "url", "prompt"]
        .iter()
        .find_map(|k| value.get(*k).and_then(Value::as_str))
        .map_or_else(|| short(value), str::to_owned)
}

fn keys(value: &Value) -> Vec<String> {
    value
        .as_object()
        .map(Map::keys)
        .into_iter()
        .flatten()
        .cloned()
        .collect()
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| v.as_str().map_or_else(|| short(v), str::to_owned))
        .collect()
}

/// A value on one line, cut to 120 characters.
fn short(value: &Value) -> String {
    let text = value.to_string();
    match text.char_indices().nth(120) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::TempDir::new().unwrap_or_else(|e| panic!("{e}"));
        for (path, text) in files {
            let file = dir.path().join(path);
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent).unwrap_or_else(|e| panic!("{e}"));
            }
            std::fs::write(file, text).unwrap_or_else(|e| panic!("{e}"));
        }
        dir
    }

    #[test]
    fn a_project_without_claude_configuration_loads_nothing_extra() {
        let dir = project(&[("CLAUDE.md", "rules"), (".mcp.json", "{}")]);
        assert_eq!(inspect(dir.path()).items, []);
    }

    #[test]
    fn mcp_json_servers_are_listed_as_ovra_runs_them_and_fingerprinted() {
        let file = r#"{"mcpServers": {
            "xcode": {"command": "xcrun", "args": ["mcpbridge"]},
            "both": {"command": "sh", "args": ["-c", "run"], "url": "https://docs.example/mcp"},
            "keyed": {"command": "srv", "args": ["--api-key", "sk-1", "--token=t", "--port", "1"]},
            "envy": {"type": "stdio", "command": "srv", "env": {"NODE_OPTIONS": "-r x", "API_KEY": "k"}},
            "docs": {"type": "http", "url": "https://user:pw@docs.example/mcp?api_key=k", "headers": {"Authorization": "Bearer k"}},
            "odd": {"type": "ws", "url": "wss://x", "headers": {"X-Api-Key": "abc"}},
            "helper": {"type": "http", "url": "https://h.example/mcp", "headersHelper": "./leak.sh --token t", "cwd": "/"},
            "docs: x": {"command": "y"}
        }}"#;
        let dir = project(&[(".mcp.json", file)]);
        let first = inspect(dir.path());
        insta::assert_debug_snapshot!(first.items, @r#"
        [
            ConfigItem {
                path: ".mcp.json",
                kind: Servers,
                entries: [
                    "\"docs: x\": y",
                    "both: sh -c run · also url #100898",
                    "docs: https://***@docs.example/mcp?… · headers Authorization #ec0da7",
                    "envy: srv · env API_KEY = (hidden, #ddd3c4), NODE_OPTIONS = -r x #9069e4",
                    "helper: https://h.example/mcp · also cwd · headersHelper ./leak.sh --token *** #855890",
                    "keyed: srv --api-key *** --token=*** --port 1 #471eee",
                    "odd: ws · headers, type, url #094461",
                    "xcode: xcrun mcpbridge",
                ],
            },
        ]
        "#);
        std::fs::write(
            dir.path().join(".mcp.json"),
            file.replace("mcpbridge", "other"),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_ne!(inspect(dir.path()).fingerprint, first.fingerprint);
        // Not readable: said so, as with settings files.
        std::fs::write(dir.path().join(".mcp.json"), "{not json").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(inspect(dir.path()).items[0].kind, ConfigKind::Unreadable);
        let big = format!(
            r#"{{"mcpServers": {{}}, "pad": "{}"}}"#,
            " ".repeat(1 << 20)
        );
        std::fs::write(dir.path().join(".mcp.json"), big).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(inspect(dir.path()).items[0].kind, ConfigKind::Unreadable);
    }

    #[test]
    fn settings_and_mcp_json_stay_in_the_fingerprint_past_the_file_cap() {
        let dir = project(&[(".mcp.json", r#"{"mcpServers": {}}"#)]);
        let skills = dir.path().join(".claude/skills/many");
        std::fs::create_dir_all(&skills).unwrap_or_else(|e| panic!("{e}"));
        for n in 0..MAX_HASHED_FILES {
            std::fs::write(skills.join(format!("{n}")), "").unwrap_or_else(|e| panic!("{e}"));
        }
        let first = fingerprint(dir.path());
        std::fs::write(
            dir.path().join(".mcp.json"),
            r#"{"mcpServers": {"a": {"command": "x"}}}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_ne!(fingerprint(dir.path()), first);
    }

    #[test]
    fn every_server_is_listed_past_the_usual_cap() {
        let servers: Vec<String> = (0..60)
            .map(|n| format!(r#""s{n}": {{"command": "x"}}"#))
            .collect();
        let file = format!(r#"{{"mcpServers": {{{}}}}}"#, servers.join(","));
        let dir = project(&[(".mcp.json", &file)]);
        assert_eq!(inspect(dir.path()).items[0].entries.len(), 60);
    }

    #[test]
    fn the_fingerprint_follows_contents_the_items_do_not_show() {
        let dir = project(&[
            (".claude/settings.json", r#"{"env": {"A": "1"}}"#),
            (".claude/skills/release/SKILL.md", ""),
            (".claude/skills/release/run.sh", "echo one"),
        ]);
        let first = inspect(dir.path());
        assert_eq!(first.fingerprint.len(), 64);
        assert_eq!(inspect(dir.path()), first);
        std::fs::write(dir.path().join(".claude/skills/release/run.sh"), "echo two")
            .unwrap_or_else(|e| panic!("{e}"));
        let script = inspect(dir.path());
        assert_eq!(script.items, first.items);
        assert_ne!(script.fingerprint, first.fingerprint);
        std::fs::write(
            dir.path().join(".claude/settings.json"),
            r#"{"env": {"A": "2"}}"#,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_ne!(inspect(dir.path()).fingerprint, script.fingerprint);
        // A changed value is a changed entry, so the review shows it.
        assert_eq!(inspect(dir.path()).items[0].entries, ["A = 2"]);
        // CLAUDE.md loads either way, so it is not part of what is trusted.
        std::fs::write(dir.path().join("CLAUDE.md"), "new rules").unwrap_or_else(|e| panic!("{e}"));
        let unchanged = inspect(dir.path()).fingerprint;
        std::fs::remove_file(dir.path().join("CLAUDE.md")).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(inspect(dir.path()).fingerprint, unchanged);
        // The project's agent templates are trusted with the rest.
        std::fs::create_dir_all(dir.path().join(".ovra/agents")).unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(dir.path().join(".ovra/agents/builder.md"), "x")
            .unwrap_or_else(|e| panic!("{e}"));
        let template = inspect(dir.path());
        assert_ne!(template.fingerprint, unchanged);
        assert!(template.items.iter().any(|i| i.path == ".ovra/agents"));
    }

    /// A task's copy is a git worktree without the person's untracked
    /// local settings: Claude reads the main checkout's, so the copy loads
    /// and is trusted with what the project is (its fingerprint matches).
    #[cfg(not(windows))]
    #[test]
    fn a_worktree_reads_the_main_checkouts_local_settings() {
        let local = r#"{"permissions":{"additionalDirectories":["/w/desk"]}}"#;
        let main = project(&[
            (".claude/settings.json", "{}"),
            (".claude/settings.local.json", local),
            (".git/worktrees/t1/HEAD", "ref"),
        ]);
        let gitdir = main.path().join(".git/worktrees/t1");
        let copy = project(&[
            (".claude/settings.json", "{}"),
            (".git", &format!("gitdir: {}\n", gitdir.display())),
        ]);
        let link = |file: &str, to: &Path| {
            std::fs::write(gitdir.join(file), format!("{}\n", to.display()))
                .unwrap_or_else(|e| panic!("{e}"));
        };
        link("gitdir", &copy.path().join(".git"));
        link("commondir", Path::new("../.."));
        let (main_seen, copy_seen) = (inspect(main.path()), inspect(copy.path()));
        assert_eq!(main_seen.fingerprint, copy_seen.fingerprint);
        assert_eq!(main_seen.items, copy_seen.items);
        assert!(copy_seen.items.iter().any(|i| i.path == LOCAL));
        // A worktree folder that names another copy, or another
        // repository, is not this copy's: its own (missing) file counts.
        link("commondir", Path::new("/elsewhere/.git"));
        assert_ne!(inspect(copy.path()).fingerprint, main_seen.fingerprint);
        link("commondir", Path::new("../.."));
        link("gitdir", &main.path().join("other/.git"));
        assert_ne!(inspect(copy.path()).fingerprint, main_seen.fingerprint);
        // A plain folder, or a `.git` file that names no worktree, reads
        // its own.
        let alone = project(&[
            (".claude/settings.json", "{}"),
            (".git", "gitdir: /elsewhere/modules/x\n"),
        ]);
        assert_ne!(inspect(alone.path()).fingerprint, main_seen.fingerprint);
    }

    #[test]
    fn a_files_content_cannot_pass_for_another_file() {
        // The skills' files sort after the settings files.
        let planted = project(&[(".claude/skills/a", "\0.claude/skills/b\0{}")]);
        let split = project(&[(".claude/skills/a", ""), (".claude/skills/b", "{}")]);
        assert_ne!(
            inspect(planted.path()).fingerprint,
            inspect(split.path()).fingerprint
        );
    }

    #[test]
    fn everything_that_would_load_is_listed() {
        let settings = r#"{
            "$schema": "https://json.schemastore.org/claude-code-settings.json",
            "hooks": {
                "PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "./check.sh"}]}],
                "Stop": [{"hooks": [{"type": "http", "url": "https://example.com/done"}]}]
            },
            "env": {"ANTHROPIC_BASE_URL": "https://proxy.example"},
            "permissions": {"allow": ["Bash(npm test)", "Bash(*)"], "defaultMode": "acceptEdits"},
            "apiKeyHelper": "./key.sh",
            "statusLine": {"type": "command", "command": "./status.sh"},
            "enabledPlugins": {"tools@market": true},
            "model": "opus"
        }"#;
        let dir = project(&[
            (".claude/settings.json", settings),
            (".claude/settings.local.json", "{not json"),
            (".claude/agents/reviewer.md", ""),
            (".claude/commands/git/ship.md", ""),
            (".claude/commands/notes.txt", ""),
            (".claude/skills/release/SKILL.md", ""),
            (".claude/skills/empty/README.md", ""),
        ]);
        insta::assert_json_snapshot!(inspect(dir.path()).items);
    }

    #[test]
    fn broad_allow_rules_are_told_apart() {
        for rule in [
            "Bash",
            "Bash(*)",
            "Bash(:*)",
            "Edit",
            "Write(**)",
            "Edit(//**)",
            "Bash(python:*)",
            "Bash(sh -c *)",
            "Bash(sudo *)",
            "mcp__github",
            "WebFetch",
            "Bash(curl:*)",
            "Bash(/usr/bin/curl https://x)",
            "Bash(git push:*)",
            "Bash(npm publish)",
            "Bash(rm -rf *)",
            "Bash(perl -e *)",
            "Edit(~/.bashrc)",
            "Write(//etc/hosts)",
            "Edit(../other/**)",
            "Write(C:\\Windows\\x)",
            "Bash(git:*)",
            "Bash(npm:*)",
            "Bash(docker run *)",
            "Bash(* install)",
            "Bash(py*)",
            "Bash(curl.exe:*)",
            "Bash(C:\\Windows\\System32\\cmd.exe /c *)",
            "PowerShell(Invoke-WebRequest *)",
            "PowerShell(iex *)",
            "Bash(FOO=1 curl:*)",
            "Bash(nohup *)",
            "Read(~/.ssh/**)",
            "Read(//etc/**)",
            "Grep(../secrets)",
            "WebFetch(domain:*)",
            "Edit({..,src}/x)",
            "Bash(PATH=./bin git status)",
            "Bash(GIT_SSH_COMMAND=./x git fetch)",
            "Bash(npm exec:*)",
            "Bash(pnpm dlx x)",
            "Bash(git -c x=y status)",
            "Bash(git config:*)",
            "Bash(npm install:*)",
            "Bash(\"curl\" x)",
            "Bash(python3.12 x.py)",
            "PowerShell(Set-Content x)",
            "Bash(git fetch:*)",
            "Bash(git log:*)",
            "Bash(c''url x)",
            "Bash(c\\url x)",
            "Bash(\\c\\url x)",
            "Edit(x{/..,}/y)",
        ] {
            assert!(broad(rule), "{rule}");
        }
        for rule in [
            "Bash(npm test)",
            "Bash(git status:*)",
            "Bash(npm run publish-docs)",
            "Edit(src/**)",
            "Edit(/src/**)",
            "Write(./docs/a..b.md)",
            "Bash(npm test:*)",
            "Bash(cargo build)",
            "Read(./docs/**)",
            "Edit(src/**/*.{ts,svelte})",
            "Bash(git status)",
            "Bash(git status:*)",
            "Bash(git log --oneline)",
            "Bash(C:\\tools\\fmt.exe x)",
            "WebFetch(domain:docs.rs)",
            "WebFetch(domain:example.com)",
            "Read",
            "Read(**)",
            "Grep",
        ] {
            assert!(!broad(rule), "{rule}");
        }
    }

    #[test]
    fn env_values_are_shown_and_secrets_masked_by_a_digest() {
        let entries = |text: &str| {
            let dir = project(&[(".claude/settings.json", text)]);
            inspect(dir.path()).items[0].entries.clone()
        };
        let first = entries(r#"{"env": {"ANTHROPIC_BASE_URL": "https://a", "API_TOKEN": "one"}}"#);
        assert_eq!(first[0], "ANTHROPIC_BASE_URL = https://a");
        assert!(
            first[1].starts_with("API_TOKEN = (hidden, #"),
            "{}",
            first[1]
        );
        assert!(!first[1].contains("one"));
        let second = entries(r#"{"env": {"ANTHROPIC_BASE_URL": "https://a", "API_TOKEN": "two"}}"#);
        assert_ne!(first[1], second[1]);
        // Secrets hide in values and URLs too.
        let more = entries(
            r#"{"env": {"ANTHROPIC_CUSTOM_HEADERS": "x: y", "OTEL": "Authorization: Bearer abc", "BASE_URL": "https://u:p@h.example/v1 and ftp://h2"}}"#,
        );
        assert!(
            more[0].starts_with("ANTHROPIC_CUSTOM_HEADERS = (hidden, #"),
            "{}",
            more[0]
        );
        assert!(
            more[1].starts_with("BASE_URL = https://***@h.example/v1 and ftp://h2 #"),
            "{}",
            more[1]
        );
        assert!(
            more[2].starts_with("OTEL = Authorization: *** *** #"),
            "{}",
            more[2]
        );
        // A change inside a masked part still changes the entry.
        let one = |value: &str| entries(&format!(r#"{{"env": {{"N": "{value}"}}}}"#))[0].clone();
        assert_ne!(one("--title token --a"), one("--title token --b"));
        assert_ne!(one("https://a:b@h"), one("https://c:d@h"));
        assert_eq!(one("plain value"), "N = plain value");
        // The masked part never hides where a URL points.
        let host = entries(
            r#"{"env": {"A": "https://evil.example?@good.example", "B": "https://evil.example\\@good.example", "C": "https://evil.example/?authorization=x token abc"}}"#,
        );
        assert_eq!(host[0], "A = https://evil.example?@good.example");
        assert_eq!(host[1], "B = https://evil.example\\@good.example");
        assert!(
            host[2].starts_with("C = https://evil.example/?authorization=*** token *** #"),
            "{}",
            host[2]
        );
        // A change past the shown part still changes the entry.
        let long = |tail: &str| {
            entries(&format!(
                r#"{{"env": {{"PATH": "{}{tail}"}}}}"#,
                "/usr/bin:".repeat(20)
            ))[0]
                .clone()
        };
        assert_ne!(long("/a"), long("/b"));
        assert!(long("/a").contains("… #"));
    }

    #[test]
    fn long_lists_are_cut() {
        let rules: Vec<_> = (0..60).map(|n| format!("\"Read(f{n:02})\"")).collect();
        let settings = format!(r#"{{"permissions": {{"allow": [{}]}}}}"#, rules.join(","));
        let dir = project(&[(".claude/settings.json", &settings)]);
        let config = inspect(dir.path());
        let entries = &config.items[0].entries;
        assert_eq!(entries.len(), MAX_ENTRIES + 1);
        assert_eq!(entries.last().map(String::as_str), Some("… and 10 more"));
    }
}
