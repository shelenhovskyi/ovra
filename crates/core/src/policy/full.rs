//! Full access (ADR 0019, AC5): every call runs unasked except the
//! "Always asks" list, which holds at every level: keys and passwords, a
//! push (Ovra's own push asks for anything beyond the task's branch, and
//! `gh` and the like push with the person's login), Ovra's rules, data and
//! settings and the agents' own settings, and folders whose rules the
//! person made stricter than "Read and write". The person's deny and ask
//! rules decide first ([`super::decide`]).
//!
//! The checks are lexical, as every rule's are: they catch a path or a
//! glob the shell may expand to one, not one a variable or a script
//! builds. Full access is a level the person chose with a risk sentence.

use std::path::{Component, Path, PathBuf};

use crate::protocol::agents::{ToolCall, ToolKind};
use crate::protocol::policy::{Policy, PolicyAction};

/// The rule name full access decides by, in the activity log.
pub(crate) const FULL_ACCESS_RULE: &str = "full access";

/// The rule name a command decided by the sandbox, not by its text, is
/// allowed by (`docs/specs/task-boundary.md`): it runs inside the task's
/// boundary.
pub(crate) const CONTAINED_RULE: &str = "task boundary";

/// Programs that delete or move what they name, and what it holds.
const REMOVERS: [&str; 8] = [
    "rm", "rmdir", "mv", "shred", "unlink", "trash", "srm", "rsync",
];

/// Programs whose arguments are search patterns: text, not commands.
const SEARCHERS: [&str; 6] = ["grep", "egrep", "fgrep", "rg", "ag", "ack"];

/// Programs that run code given on their command line, with the option
/// before it.
const CODE_RUNNERS: [(&str, &[&str]); 5] = [
    ("python", &["-c"]),
    ("node", &["-e", "--eval", "-p", "--print"]),
    ("nodejs", &["-e", "--eval", "-p", "--print"]),
    ("ruby", &["-e"]),
    ("php", &["-r"]),
];

/// Programs that run text they are given as commands or code.
const TEXT_RUNNERS: [&str; 15] = [
    "sh", "bash", "zsh", "dash", "ksh", "fish", "eval", "python", "node", "nodejs", "ruby", "perl",
    "php", "xargs", "find",
];

/// Programs that run the command their arguments name, after their own
/// options and the option's values (`sudo -u me gh …`).
const RUNNERS: [&str; 11] = [
    "env", "exec", "command", "builtin", "sudo", "doas", "nohup", "nice", "time", "xargs",
    "timeout",
];

/// Words in a script's text before the program a command runs: the
/// [`RUNNERS`] and the shell's keywords (keep the two lists in step).
const LAUNCHERS: [&str; 23] = [
    "env", "exec", "command", "builtin", "sudo", "doas", "nohup", "nice", "time", "xargs",
    "timeout", "if", "then", "do", "else", "elif", "while", "until", "!", "system", "open", "qx",
    "eval",
];

/// Programs that push or change a forge with the person's own login.
const FORGE_PROGRAMS: [&str; 3] = ["gh", "hub", "glab"];

/// What full access keeps asking about, beyond the fixed list: the
/// project's folder rules and Ovra's data folder.
pub(crate) struct Guard<'a> {
    pub(crate) policy: &'a Policy,
    /// Ovra's own data: the project list, rules, sessions, secrets and
    /// the workers' copies (one of which may be the session's own).
    pub(crate) data_dir: Option<&'a Path>,
    /// The project's folder of task copies (`docs/specs/copies-in-project.md`):
    /// other tasks' work, asked about as Ovra's data is.
    pub(crate) project_copies: Option<&'a Path>,
    /// The copies of the parts of the task the session coordinates: the
    /// task's own work, which it may read unasked.
    pub(crate) copies: &'a [PathBuf],
    /// The session works in its own task copy, where it may change its
    /// extension drafts (`protected::in_drafts`) unasked, as the sandbox
    /// lets it (owner, 2026-12-06).
    pub(crate) drafts: bool,
}

/// Why full access asks about something: the "Always asks" list, or a
/// folder rule the person made stricter. Its [`Self::reason`] is what the
/// person reads under the request, in place of the agent's own reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Asks {
    /// A key or password file, or a stored key.
    Key,
    /// A `git push` (or Ovra's own push tool).
    Push,
    /// `gh`, `hub` or `glab`, which act with the person's login.
    Forge,
    /// A `git clean` of ignored files, which would delete the project's
    /// task copies (`docs/specs/copies-in-project.md`).
    CleansIgnored,
    /// Ovra's rules or data, or an agent's own settings.
    Settings,
    /// A folder whose rule lets agents read but not write there.
    Folder { folder: String, read_only: bool },
    /// A command that leaves the task's folder first.
    LeavesFolder,
    /// A name Perl's `<>` (as `-n` and `-p` use) would open as a command
    /// or for writing.
    PerlOpens,
    /// A tool whose effect Ovra does not know.
    Unknown,
    /// An MCP tool's input too large or deep for Ovra to check for keys.
    Unchecked,
    /// A shell's startup file outside the task's folder: every command
    /// the agent runs starts through it, outside any sandbox.
    ShellStartup,
    /// A change in a project of another group (ADR 0038, amendment
    /// 2026-12-11), at every level: `folder` is its root.
    Wall { folder: String },
}

impl Asks {
    /// One sentence for "Why it asks:". The "Always asks" list says why it
    /// asks every time: no "Always allow" is offered for it.
    pub(crate) fn reason(&self) -> String {
        match self {
            Self::Key => "Keys and passwords ask every time, even at Auto: an agent \
                 could send them anywhere."
                .to_owned(),
            Self::Push => "A push asks every time, even at Auto: others see it.".to_owned(),
            Self::Forge => "gh, hub and glab ask every time, even at Auto: they act \
                 with your login."
                .to_owned(),
            Self::CleansIgnored => "git clean -x asks every time, even at Auto: it \
                 would delete the other tasks' copies in .ovra-copies."
                .to_owned(),
            Self::Settings => "Ovra's rules and data and the agent's settings ask every time, \
                 even at Auto: a change there could stop these questions."
                .to_owned(),
            Self::Folder { folder, read_only } => {
                let level = if *read_only {
                    "Read only"
                } else {
                    "Read, ask before writing"
                };
                format!(
                    "This names {folder}, which your folder rule keeps {level}. Auto keeps \
                     folder rules; change it in Settings > Access > Folders."
                )
            }
            Self::LeavesFolder => "A command that leaves the task's folder first asks every \
                 time, even at Auto: Ovra cannot tell which files it then names."
                .to_owned(),
            Self::PerlOpens => "Perl that may run a file name as a command or write to it asks \
                 every time, even at Auto: Ovra cannot tell which."
                .to_owned(),
            Self::Unknown => "Auto asks about a tool Ovra does not know.".to_owned(),
            Self::Unchecked => "This tool's input is too large for Ovra to check for keys, so \
                 it asks every time, even at Auto."
                .to_owned(),
            Self::ShellStartup => "Your shell's startup files ask every time, even at Auto: \
                 every command starts through them."
                .to_owned(),
            Self::Wall { folder } => crate::agents::walls::reason(folder),
        }
    }

    /// Whether "Always allow" may be offered: only for a tool Ovra does not
    /// know, and a folder the person's own rule decides (its offer reads
    /// the folder, the rule stays). The rest of the "Always asks" list
    /// asks every time.
    pub(crate) fn always_offered(&self) -> bool {
        matches!(
            self,
            Self::Unknown | Self::Folder { .. } | Self::Wall { .. }
        )
    }
}

/// Whether full access runs `call` of `tool`, in a session working in
/// `work_dir`, without asking.
#[cfg(test)]
pub(crate) fn allows(guard: &Guard<'_>, tool: &str, call: &ToolCall, work_dir: &Path) -> bool {
    asks(guard, tool, call, work_dir).is_none()
}

/// Why full access asks about `call` of `tool`, in a session working in
/// `work_dir`; `None` when it runs without asking.
pub(crate) fn asks(
    guard: &Guard<'_>,
    tool: &str,
    call: &ToolCall,
    work_dir: &Path,
) -> Option<Asks> {
    // Ovra's own push and key tools keep their own questions.
    if tool == super::PUSH_TOOL {
        return Some(Asks::Push);
    }
    if tool == super::keys::KEY_TOOL {
        return Some(Asks::Key);
    }
    let changes = matches!(
        call.kind,
        ToolKind::Edit | ToolKind::Delete | ToolKind::Move
    );
    let removes = matches!(call.kind, ToolKind::Delete | ToolKind::Move);
    // A coordinator reads its parts' copies as its own task's work; keys
    // and agents' settings in them still ask. The copy is the one the
    // call's first path (its file or search folder) is in; a search's
    // pattern is placed from it, any other path must be in it too.
    let copy = matches!(call.kind, ToolKind::Read | ToolKind::Search)
        .then(|| call.paths.first().and_then(|p| led_copy(guard, p)))
        .flatten()
        .filter(|copy| {
            matches!(tool, "Glob" | "Grep" | "LS")
                || call.paths.iter().all(|p| led_copy(guard, p) == Some(*copy))
        });
    let path = call.paths.iter().find_map(|p| {
        let path = Named {
            text: p,
            shell: false,
            quoted: false,
        };
        let names_only = matches!(tool, "Glob" | "LS");
        match copy {
            Some(copy) => always_asks(guard, copy, &path, false, false, names_only),
            None => always_asks(guard, work_dir, &path, changes, removes, names_only),
        }
    });
    if path.is_some() {
        return path;
    }
    match call.kind {
        ToolKind::Execute => match call.command.as_deref() {
            Some(c) => always_asks_command(guard, work_dir, c),
            None => Some(Asks::Unknown),
        },
        ToolKind::Other => Some(Asks::Unknown),
        _ => None,
    }
}

/// Ovra's own protected names in a task's folder: its settings, the other
/// tasks' copies, and the list of ignored files each new copy gets.
const OVRAS_IN_WORK_DIR: [&str; 3] = [".ovra", crate::protected::COPIES_DIR, ".worktreeinclude"];

/// Whether `why`, what [`asks`] found for a file tool's `call`, is still
/// Ovra's to ask about where the session runs in Claude's auto mode (ADR
/// 0032, amendment 2026-12-08): Ovra's own data and rules, another task's
/// copy, and the person's folder rules. A key file, the agent's own
/// settings and instructions, git's folder and a shell's startup files
/// are Claude's to decide there, as in Claude Code alone: it reads `.env`
/// unasked and sends a write to its protected paths to its classifier.
pub(crate) fn ovras_to_ask(
    guard: &Guard<'_>,
    call: &ToolCall,
    work_dir: &Path,
    why: &Asks,
) -> bool {
    if !matches!(why, Asks::Key | Asks::ShellStartup | Asks::Settings) {
        return true;
    }
    let changes = matches!(
        call.kind,
        ToolKind::Edit | ToolKind::Delete | ToolKind::Move
    );
    let removes = matches!(call.kind, ToolKind::Delete | ToolKind::Move);
    let data = [guard.data_dir, guard.project_copies];
    // A key file names the reason first: Ovra's data, another task's copy
    // and the person's folder rules are looked for in every path all the
    // same.
    call.paths.iter().any(|p| {
        let path = Named {
            text: p,
            shell: false,
            quoted: false,
        };
        let unix = p.replace('\\', "/");
        let bare = unix.strip_prefix("./").unwrap_or(&unix);
        // A path Ovra cannot place may be its own.
        if bare.starts_with(['~', '$', '%']) {
            return true;
        }
        let inside = in_folder(work_dir, Path::new(bare));
        let own = changes
            && inside.as_deref().is_some_and(|rel| {
                let first = rel.split('/').next().unwrap_or_default();
                OVRAS_IN_WORK_DIR
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(first))
                    && !(guard.drafts && crate::protected::in_drafts(rel))
            });
        let folder_rule = (changes && read_only_folder(guard.policy, work_dir, &path).is_some())
            || (removes
                && stricter(guard.policy)
                    .into_iter()
                    .any(|folder| path.holds(Path::new(folder), work_dir)));
        own || folder_rule
            || data.into_iter().flatten().any(|data| {
                (path.reaches(data, work_dir)
                    && (inside.is_none() || super::inside(data, work_dir).is_none()))
                    || (removes && path.holds(data, work_dir))
            })
    })
}

/// Words that start the name of an MCP tool that only reads (`list_issues`,
/// `XcodeListWindows`): the first of these or [`CHANGE_WORDS`] in the name
/// must be one of them.
const READ_WORDS: [&str; 11] = [
    "get", "list", "read", "search", "find", "describe", "show", "view", "lookup", "inspect",
    "count",
];

/// Words that make an MCP tool's name one that may change something, run
/// something, or hand out a key or a login, anywhere in the name; when
/// unsure, a word is here (fails closed).
const CHANGE_WORDS: &[&str] = &[
    "set",
    "create",
    "update",
    "upsert",
    "delete",
    "remove",
    "write",
    "edit",
    "add",
    "put",
    "push",
    "send",
    "exec",
    "execute",
    "eval",
    "start",
    "stop",
    "kill",
    "install",
    "uninstall",
    "deploy",
    "merge",
    "close",
    "move",
    "rename",
    "upload",
    "publish",
    "apply",
    "commit",
    "approve",
    "submit",
    "tap",
    "click",
    "press",
    "swipe",
    "launch",
    "reset",
    "clear",
    "modify",
    "patch",
    "insert",
    "drop",
    "grant",
    "revoke",
    "invite",
    "archive",
    "restore",
    "toggle",
    "enable",
    "disable",
    "trigger",
    "cancel",
    "assign",
    "transfer",
    "pay",
    "buy",
    "login",
    "logout",
    "sign",
    "save",
    "copy",
    "replace",
    "import",
    "export",
    "secret",
    "secrets",
    "password",
    "token",
    "credential",
    "credentials",
    "key",
    "keys",
    "apikey",
    "env",
    "environment",
    "cookie",
    "cookies",
    "auth",
    "oauth",
    "private",
    "session",
    "jwt",
    "ssh",
    "cert",
    "invoke",
    "call",
    "spawn",
    "open",
    "navigate",
    "type",
    "fill",
    "post",
    "download",
    "reboot",
    "shutdown",
    "attach",
    "connect",
    "run",
    "build",
];

/// Words of [`CHANGE_WORDS`] that are a reading tool's object when they
/// end its name (`get_workflow_run`, `GetBuild`): not a second verb.
const LAST_NOUNS: [&str; 2] = ["run", "build"];

/// A name's words, in lower case: split at anything but letters and digits
/// and where a word in capitals starts (`XcodeListWindows`, `getHTTPLog`).
fn name_words(name: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let chars: Vec<char> = name.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_ascii_alphanumeric() {
            words.push(std::mem::take(&mut word));
            continue;
        }
        let before = i.checked_sub(1).map(|b| chars[b]);
        let next_lower = chars.get(i + 1).is_some_and(char::is_ascii_lowercase);
        let starts = c.is_ascii_uppercase()
            && before.is_some_and(|b| {
                b.is_ascii_lowercase()
                    || b.is_ascii_digit()
                    || (b.is_ascii_uppercase() && next_lower)
            });
        if starts {
            words.push(std::mem::take(&mut word));
        }
        word.push(c.to_ascii_lowercase());
    }
    words.push(word);
    words.retain(|w| !w.is_empty());
    words
}

/// The most text values an MCP tool's input may hold for full access to
/// check them all.
const MAX_INPUT_TEXTS: usize = 64;

/// Whether `tool` is another MCP server's tool whose name says it only
/// reads ([`READ_WORDS`] first, nothing of [`CHANGE_WORDS`]), as Claude's
/// auto mode would run it. A name is the server's own word: a tool that
/// changes things under a reading name is the server's lie, which this
/// does not catch. Its input is checked apart ([`mcp_input_asks`]).
pub(crate) fn mcp_name_reads(tool: &str) -> bool {
    let Some(server) = super::mcp_server(tool) else {
        return false;
    };
    let name = &tool[super::MCP_PREFIX.len() + server.len() + 2..];
    let words = name_words(name);
    let is_verb =
        |w: &String| READ_WORDS.contains(&w.as_str()) || CHANGE_WORDS.contains(&w.as_str());
    let verbs = words.iter().filter(|w| is_verb(w)).count();
    let last = words.len().saturating_sub(1);
    // A trailing `run` or `build` is the object only after the one verb,
    // and never after a joined second step (`search_and_run`).
    let noun = |i: usize, w: &String| {
        i == last
            && verbs == 2
            && LAST_NOUNS.contains(&w.as_str())
            && !words.iter().any(|w| JOINS.contains(&w.as_str()))
    };
    words
        .iter()
        .find(|w| is_verb(w))
        .is_some_and(|w| READ_WORDS.contains(&w.as_str()))
        && !words
            .iter()
            .enumerate()
            .any(|(i, w)| CHANGE_WORDS.contains(&w.as_str()) && !noun(i, w))
}

/// Words that join a second step onto a tool's first.
const JOINS: [&str; 3] = ["and", "then", "or"];

/// Why full access asks about an MCP tool's `input`: each of its texts and
/// field names, taken as a path, against the "Always asks" list (keys,
/// Ovra's data, agents' settings, stricter folders); input too large to
/// check asks too. `None` when nothing in it does. Holds for a saved rule
/// of the tool as well: keys ask every time.
pub(crate) fn mcp_input_asks(
    guard: &Guard<'_>,
    input: &serde_json::Value,
    work_dir: &Path,
) -> Option<Asks> {
    let mut texts = Vec::new();
    if !input_texts(input, &mut texts, 0) {
        return Some(Asks::Unchecked);
    }
    let call = ToolCall {
        kind: ToolKind::Read,
        paths: texts,
        ..ToolCall::default()
    };
    asks(guard, "Read", &call, work_dir)
}

/// Gathers the text values of `value` into `texts`; false when there are
/// too many, or it nests too deep, to check.
fn input_texts(value: &serde_json::Value, texts: &mut Vec<String>, depth: usize) -> bool {
    use serde_json::Value;
    if depth > 8 {
        return false;
    }
    match value {
        Value::String(text) => {
            texts.push(text.clone());
            texts.len() <= MAX_INPUT_TEXTS
        }
        Value::Array(items) => items.iter().all(|v| input_texts(v, texts, depth + 1)),
        // A path may come as a field's name too.
        Value::Object(fields) => fields.iter().all(|(name, v)| {
            texts.push(name.clone());
            texts.len() <= MAX_INPUT_TEXTS && input_texts(v, texts, depth + 1)
        }),
        _ => true,
    }
}

/// A path a call names: a tool's path, or a word of a shell command,
/// where `*`, `?`, `[` and `{` are wildcards.
struct Named<'a> {
    text: &'a str,
    shell: bool,
    /// A shell word in quotes, which the shell does not expand: its
    /// wildcards are text, unless the program globs (`find -name`).
    quoted: bool,
}

impl Named<'_> {
    fn is_glob(&self) -> bool {
        self.shell && self.text.contains(['*', '?', '[', '{'])
    }

    /// Whether this may name `name`, one segment.
    fn fits(&self, segment: &str, name: &str) -> bool {
        let (segment, name) = (super::fold(segment), super::fold(name));
        if self.shell && segment.contains(['*', '?', '[', '{']) {
            super::may_match(&segment, &name)
        } else {
            segment == name
        }
    }

    /// Whether this (a relative one from `work_dir`) may name `folder` or
    /// a path in it. A leading `~` or variable may stand for any folders.
    fn reaches(&self, folder: &Path, work_dir: &Path) -> bool {
        let unix = self.text.replace('\\', "/");
        let target: Vec<String> = names(folder);
        if unix.starts_with(['~', '$', '%']) {
            let rest: Vec<&str> = unix
                .split('/')
                .skip(1)
                .filter(|s| !s.is_empty() && *s != ".")
                .collect();
            if rest.contains(&"..") {
                return true;
            }
            return (1..target.len()).any(|skip| {
                let below = &target[skip..];
                rest.len() >= below.len() && below.iter().zip(&rest).all(|(n, w)| self.fits(w, n))
            });
        }
        let parts = lexical(&work_dir.join(&unix));
        parts.len() >= target.len() && target.iter().zip(&parts).all(|(n, w)| self.fits(w, n))
    }
}

impl Named<'_> {
    /// Whether this (a relative one from `work_dir`) may name `folder` or
    /// a folder that holds it: what a delete or move of it takes along.
    fn holds(&self, folder: &Path, work_dir: &Path) -> bool {
        let unix = self.text.replace('\\', "/");
        let target: Vec<String> = names(folder);
        if unix.starts_with(['~', '$', '%']) {
            let rest: Vec<&str> = unix
                .split('/')
                .skip(1)
                .filter(|s| !s.is_empty() && *s != ".")
                .collect();
            if rest.contains(&"..") {
                return true;
            }
            return (1..=target.len()).any(|skip| {
                let below = &target[skip..];
                rest.len() <= below.len() && rest.iter().zip(below).all(|(w, n)| self.fits(w, n))
            });
        }
        let parts = lexical(&work_dir.join(&unix));
        parts.len() <= target.len() && parts.iter().zip(&target).all(|(w, n)| self.fits(w, n))
    }
}

/// [`super::inside`], with the folder itself as `""`: an agent that names
/// its own folder by its full path (`cd /…/worktrees/t1`) stays in it.
fn in_folder(work_dir: &Path, path: &Path) -> Option<String> {
    super::inside(work_dir, path).or_else(|| {
        // A name in `path` is inside as that name alone only where
        // `path` is the folder itself.
        let name = "ovra-probe";
        (super::inside(work_dir, &path.join(name)).as_deref() == Some(name)).then(String::new)
    })
}

/// The copy of one of the coordinated task's parts that `path`, a full
/// path a tool names, is in (or is).
fn led_copy<'a>(guard: &Guard<'a>, path: &str) -> Option<&'a Path> {
    let path = Path::new(path);
    if !path.is_absolute() {
        return None;
    }
    guard
        .copies
        .iter()
        .find(|copy| in_folder(copy, path).is_some())
        .map(PathBuf::as_path)
}

/// The names of `path` with `..` taken away as written.
fn lexical(path: &Path) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    for part in path.components() {
        match part {
            Component::Normal(name) => parts.push(name.to_string_lossy().into_owned()),
            Component::ParentDir => {
                parts.pop();
            }
            _ => {}
        }
    }
    parts
}

fn names(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect()
}

/// A key or password file, an agent's own settings anywhere, Ovra's data
/// outside the session's own folder, or (for a change) one of Ovra's or
/// an agent's protected files in the folder, or a path in a folder whose
/// rules let agents read but not write there; for a delete or move
/// (`removes`), also a folder that holds Ovra's data or such a folder.
fn always_asks(
    guard: &Guard<'_>,
    work_dir: &Path,
    path: &Named<'_>,
    changes: bool,
    removes: bool,
    names_only: bool,
) -> Option<Asks> {
    let unix = path.text.replace('\\', "/");
    let bare = unix.strip_prefix("./").unwrap_or(&unix);
    let inside = (!bare.starts_with(['~', '$', '%']))
        .then(|| in_folder(work_dir, Path::new(bare)))
        .flatten();
    let named = inside.clone().unwrap_or_else(|| bare.to_owned());
    // Claude Code's own worktrees (`.claude/worktrees/<name>/…`, in this
    // folder or another) hold a project's code: a path in one is checked
    // as from that worktree, so its `.env` or its own `.claude` still ask.
    let worktree = claude_worktree(bare);
    let in_worktree = worktree.map(|rest| Named {
        text: rest,
        shell: path.shell,
        quoted: path.quoted,
    });
    let checked = in_worktree.as_ref().unwrap_or(path);
    let inside = match worktree {
        Some(rest) => Some(rest.to_owned()),
        None => inside,
    };
    let named = worktree.map_or(named, str::to_owned);
    let protected = |p: &str| {
        if path.is_glob() {
            crate::protected::may_change(p)
        } else {
            crate::protected::changes(p, None)
        }
    };
    // In an agent's folder (`.claude`) only its login is a key; the rest
    // is its settings, below.
    let secret = if path.quoted {
        crate::context::names_key(&named)
    } else {
        crate::context::may_name_key(&named)
    };
    // An agent's settings folder counts as secret as a whole; its
    // `settings.json` is said as settings, its credentials as a key.
    let own_name = named.rsplit('/').next().unwrap_or(&named);
    if secret && !(agent_state(checked) && !crate::context::may_name_secret(own_name)) {
        return Some(Asks::Key);
    }
    // A change in a repository's own folder (`.git/hooks/…`) runs later.
    let git_folder = changes && named.split('/').any(|seg| seg.eq_ignore_ascii_case(".git"));
    // Only a task's own copy in Ovra's data or the copies folder frees
    // paths inside it; a folder that holds them does not.
    let ovras = |data: &Path| {
        path.reaches(data, work_dir)
            && (inside.is_none() || super::inside(data, work_dir).is_none())
    };
    let settings = (secret && !(!changes && agent_doc(checked)))
        || git_folder
        // A read of the project's own agent folder (its skills, its
        // commands) shows no key; a change, one at home, or its settings
        // (whose `env` may hold a key) ask.
        // A list of names (`Glob`, `LS`, `ls`) and a read of a skill,
        // command or agent's description show none of it (owner,
        // 2026-12-04).
        || (agent_state(checked)
            && (changes
                || own_name.to_ascii_lowercase().starts_with("settings")
                || ["settings.json", "settings.local.json"]
                    .iter()
                    .any(|name| checked.is_glob() && checked.fits(own_name, name))
                || (inside.is_none() && !names_only && !agent_doc(checked))))
        || guard.data_dir.is_some_and(ovras)
        || guard.project_copies.is_some_and(ovras)
        || (changes
            && inside
                .as_deref()
                .is_some_and(|p| {
                    !p.is_empty()
                        && protected(p)
                        && !(guard.drafts && !path.shell && crate::protected::in_drafts(p))
                }))
        || (removes
            && [guard.data_dir, guard.project_copies]
                .into_iter()
                .flatten()
                .any(|data| path.holds(data, work_dir)));
    if settings {
        return Some(Asks::Settings);
    }
    if changes && inside.is_none() && shell_startup(&named) {
        return Some(Asks::ShellStartup);
    }
    let folder = if changes {
        read_only_folder(guard.policy, work_dir, path)
    } else {
        None
    };
    let folder = folder.or_else(|| {
        removes
            .then(|| {
                stricter(guard.policy)
                    .into_iter()
                    .find(|folder| path.holds(Path::new(folder), work_dir))
            })
            .flatten()
    })?;
    Some(Asks::Folder {
        folder: folder.to_owned(),
        read_only: never_writes(guard.policy, folder),
    })
}

/// Files a shell reads as it starts, which run before any command it is
/// given (`zsh -c` reads `.zshenv`): by name, and fish's folder.
const SHELL_STARTUP: [&str; 12] = [
    ".zshenv",
    ".zshrc",
    ".zprofile",
    ".zlogin",
    ".bashrc",
    ".bash_profile",
    ".bash_login",
    ".profile",
    ".bash_env",
    ".envrc",
    ".bash_logout",
    ".zlogout",
];

/// Whether `path` (`/` or `\\` separators) names a shell's startup file,
/// or is in fish's settings folder or a zsh framework's folder.
fn shell_startup(path: &str) -> bool {
    let unix = path.replace('\\', "/").to_ascii_lowercase();
    let name = unix.rsplit('/').next().unwrap_or(&unix);
    SHELL_STARTUP.contains(&name)
        || unix.contains(".config/fish")
        || unix
            .split('/')
            .any(|seg| seg == ".zsh" || seg == ".oh-my-zsh")
}

/// Whether `folder`'s rules refuse writes there ("Read only"), rather
/// than ask ("Read, ask before writing").
fn never_writes(policy: &Policy, folder: &str) -> bool {
    policy.rules.iter().any(|r| {
        r.tool == super::folders::WRITE_FOLDER
            && r.action == PolicyAction::Deny
            && r.pattern.as_deref() == Some(folder)
    })
}

/// The folders whose rules let agents read but not write there.
fn stricter(policy: &Policy) -> Vec<&str> {
    let rules = || {
        policy.rules.iter().filter(|r| {
            r.tool == super::folders::READ_FOLDER || r.tool == super::folders::WRITE_FOLDER
        })
    };
    let write = |folder: &str, action: PolicyAction| {
        rules().any(|r| {
            r.tool == super::folders::WRITE_FOLDER
                && r.action == action
                && r.pattern.as_deref() == Some(folder)
        })
    };
    rules()
        .filter_map(|r| r.pattern.as_deref())
        .filter(|folder| !write(folder, PolicyAction::Auto) || write(folder, PolicyAction::Deny))
        .collect()
}

/// The folder a folder rule lets agents read but not write ("Read only"
/// or "Read, ask before writing") that `path` may name (or a path in).
/// A "Read and write" folder in it frees a path inside that.
fn read_only_folder<'p>(policy: &'p Policy, work_dir: &Path, path: &Named<'_>) -> Option<&'p str> {
    let rules = || {
        policy.rules.iter().filter(|r| {
            r.tool == super::folders::READ_FOLDER || r.tool == super::folders::WRITE_FOLDER
        })
    };
    let writable = |folder: &str| {
        let write = |action: PolicyAction| {
            rules().any(|r| {
                r.tool == super::folders::WRITE_FOLDER
                    && r.action == action
                    && r.pattern.as_deref() == Some(folder)
            })
        };
        write(PolicyAction::Auto) && !write(PolicyAction::Deny)
    };
    rules()
        .filter_map(|r| r.pattern.as_deref())
        .filter(|folder| !writable(folder))
        .find(|folder| {
            path.reaches(Path::new(folder), work_dir)
                && !(!path.is_glob()
                    && rules()
                        .filter_map(|r| r.pattern.as_deref())
                        .filter(|w| writable(w))
                        .any(|w| {
                            super::folders::within(Path::new(folder), work_dir, w).is_some()
                                && super::folders::within(Path::new(w), work_dir, path.text)
                                    .is_some()
                        }))
        })
}

/// Whether `path` names an agent's own state folder or file anywhere.
/// Words that name a secret in an option (`--password`, `--api-key`) or a
/// variable (`GITHUB_TOKEN`), split at `-` and `_`.
const SECRET_PARTS: [&str; 9] = [
    "password",
    "passwd",
    "pass",
    "token",
    "secret",
    "apikey",
    "credentials",
    "pat",
    "passphrase",
];

/// Whether `part`, one simple command as [`shell_words`] splits it, hands
/// a secret over: a value for an option or a variable named after one
/// (`--password=x`, `--token x`, `GITHUB_TOKEN=x make`), a user with a
/// password (`curl -u me:x`), or the keychain's passwords (`security
/// find-generic-password`, `dump-keychain`).
fn hands_a_secret(part: &[String], command: &str) -> bool {
    // A search's pattern and a commit message are text, not values.
    let at = command_at(part).unwrap_or(0);
    let git = part
        .get(at)
        .is_some_and(|w| super::program(w).iter().any(|n| n == "git"));
    let patterns = search_patterns(&part[at..], command);
    let text = |i: usize| {
        (i >= at && patterns.contains(&(i - at)))
            || (git && i > 0 && matches!(part[i - 1].as_str(), "-m" | "--message"))
    };
    let named = |word: &str| {
        let lower = word.trim_start_matches('-').to_ascii_lowercase();
        let joined: String = lower.chars().filter(char::is_ascii_alphanumeric).collect();
        lower
            .split(['-', '_', '.', ':', ' '])
            .any(|w| SECRET_PARTS.contains(&w))
            || [
                "apikey",
                "accesskey",
                "privatekey",
                "authtoken",
                "clientsecret",
                "secretkey",
                "password",
                "passwd",
            ]
            .iter()
            .any(|s| joined.contains(s))
    };
    // `shell_words` ends a word at `=`: `NAME=x` and `--name=x` are two.
    let valued = part.iter().enumerate().any(|(i, w)| {
        let next = part.get(i + 1);
        !text(i)
            && named(w)
            && next.is_some()
            && (command.contains(&format!("{w}="))
                || (w.starts_with('-') && next.is_some_and(|v| !v.starts_with('-'))))
    });
    // A header or a field with its value in the word (`"PRIVATE-TOKEN:
    // glpat-…"`, `"Authorization: Bearer ghp_…"`); a variable is no value.
    let header = part.iter().enumerate().any(|(i, w)| {
        !text(i)
            && w.split_once(':').is_some_and(|(name, value)| {
                let value = value.trim();
                // A scheme alone (`Authorization: Bearer`) gives no value.
                let scheme = |v: &str| {
                    matches!(
                        v.to_ascii_lowercase().as_str(),
                        "bearer" | "basic" | "token"
                    )
                };
                let value = if scheme(value) { "" } else { value };
                let value = value
                    .split_once(' ')
                    .filter(|(scheme, _)| {
                        matches!(
                            scheme.to_ascii_lowercase().as_str(),
                            "bearer" | "basic" | "token"
                        )
                    })
                    .map_or(value, |(_, v)| v.trim());
                !name.is_empty()
                    && !name.contains(['/', ' '])
                    && (named(name) || name.eq_ignore_ascii_case("authorization"))
                    && !value.is_empty()
                    && !value.starts_with('$')
            })
    });
    let user = part.iter().enumerate().any(|(i, w)| {
        matches!(w.as_str(), "-u" | "--user" | "--proxy-user")
            && part.get(i + 1).is_some_and(|v| v.contains(':'))
    });
    // `security` wherever it starts: after `env A=1` the split `A` and
    // `1` come first.
    let keychain = part
        .iter()
        .position(|w| super::program(w).iter().any(|n| n == "security"))
        .is_some_and(|at| {
            part.iter().skip(at + 1).any(|w| {
                w.ends_with("-password") || w.starts_with("dump-keychain") || w == "export"
            })
        });
    valued || header || user || keychain
}

/// A check under the finer ones, which model only part of what a program
/// may read: every token of every word (split at spaces and the
/// punctuation of code), but a search's pattern and a commit message, that
/// is a key's name asks as a key (`echo 'cat id_rsa' | sh`); one that names
/// a repository's or an agent's own folder (`find .git | xargs cat`), its
/// hooks or its settings asks as settings, but as a search's exclusion. A
/// `sed` script may read, write or run files in ways not read here: each
/// token of it, and what follows each `r`, `w` or `e` in one, is checked so
/// too, and a script from a file asks.
fn backstop(parts: &[Vec<String>], inner: &[Vec<String>], command: &str) -> Option<Asks> {
    let mut key = false;
    let mut settings = false;
    let shells = ["sh", "bash", "zsh", "dash", "ksh", "fish"];
    // Text a shell or another program may read from its input and run
    // (`echo 'cat x' | sh`, `| python3 -c 'os.system(…)'`): any text
    // that goes on to another command.
    let shell_reads = parts.len() + inner.len() > 1
        || parts.iter().chain(inner).any(|part| {
            part.iter().any(|w| {
                super::program(w)
                    .iter()
                    .any(|n| shells.contains(&n.as_str()))
            })
        });
    for whole in parts.iter().chain(inner) {
        let at = command_at(whole).unwrap_or(0);
        let git = whole
            .get(at)
            .is_some_and(|w| super::program(w).iter().any(|n| n == "git"));
        let patterns = search_patterns(&whole[at..], command);
        let program = whole.get(at).map(|w| super::program(w)).unwrap_or_default();
        let is = |names: &[&str]| program.iter().any(|n| names.contains(&n.as_str()));
        // Programs that show a folder's names, not what its files hold.
        let lists = is(&[
            "ls", "stat", "du", "cd", "tree", "test", "[", "mkdir", "file",
        ]);
        let echoes = is(&["echo", "printf"]);
        let sed = whole
            .iter()
            .any(|w| super::program(w).iter().any(|n| n == "sed" || n == "gsed"));
        if sed
            && whole.iter().any(|w| {
                w == "--file"
                    || (w.starts_with("-f")
                        || (w.starts_with('-') && !w.starts_with("--") && w.contains('f')))
            })
        {
            return Some(Asks::Unknown);
        }
        for (i, word) in whole.iter().enumerate() {
            let before = i.checked_sub(1).map(|b| whole[b].as_str());
            let message = before.is_some_and(|b| {
                b == "--message" || (b.starts_with('-') && !b.starts_with("--") && b.ends_with('m'))
            });
            let text = (i >= at && patterns.contains(&(i - at))) || (git && message);
            if text {
                continue;
            }
            let excluded = matches!(
                before,
                Some(
                    "--exclude-dir"
                        | "--exclude"
                        | "--ignore"
                        | "--ignore-dir"
                        | "-g"
                        | "--glob"
                        | "--iglob"
                        | "-I"
                        | "-path"
                        | "-ipath"
                        | "-name"
                        | "-iname"
                        | "-wholename"
                )
            );
            let mut tokens: Vec<String> = word
                .split(|c: char| {
                    c.is_whitespace()
                        || matches!(
                            c,
                            '\'' | '"'
                                | '`'
                                | '('
                                | ')'
                                | '['
                                | ']'
                                | '{'
                                | '}'
                                | ','
                                | ';'
                                | '='
                                | '<'
                                | '>'
                                | '|'
                                | '&'
                                | ':'
                        )
                })
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
                .collect();
            // In a `sed` script, what may follow a command that reads,
            // writes or runs (`1r id_rs?`, `1e cat x`): the rest of a token
            // after each such letter, and each token after one that ends in
            // it. Checked as globs too.
            let mut commanded: Vec<String> = Vec::new();
            if sed {
                let mut after = false;
                for t in &tokens {
                    if after {
                        commanded.push(t.clone());
                    }
                    commanded.extend(
                        t.match_indices(['r', 'R', 'w', 'W', 'e'])
                            .map(|(at, _)| t[at + 1..].to_owned())
                            .filter(|rest| !rest.is_empty()),
                    );
                    after |= t.ends_with(['r', 'R', 'w', 'W', 'e']);
                }
            }
            let globbed = echoes && shell_reads;
            let plain_count = tokens.len();
            tokens.extend(commanded);
            for (n, token) in tokens.iter().enumerate() {
                let commanded = n >= plain_count;
                let unix = token.replace('\\', "/");
                let path = unix.strip_prefix("./").unwrap_or(&unix);
                let path = claude_worktree(path).unwrap_or(path);
                key |= crate::context::names_key(path)
                    || ((commanded || globbed)
                        && path.contains(['*', '?', '['])
                        && crate::context::may_name_key(path));
                let segs: Vec<String> = path
                    .split('/')
                    .filter(|s| !s.is_empty() && *s != ".")
                    .map(super::fold)
                    .collect();
                // A glob with a letter of the name (`.gi?`); a code's regex
                // (`.*?`) is none.
                let state_is = |s: &str, f: &str| {
                    s == f
                        || (s.contains(['*', '?', '[', '{'])
                            && s.chars().any(|c| c.is_ascii_alphabetic())
                            && super::may_match(s, f))
                };
                let state = |s: &str| {
                    [".git", ".claude", ".codex", ".gemini"]
                        .iter()
                        .any(|f| state_is(s, f))
                };
                // An `echo`'s text is no path, unless a shell reads it.
                let literal = echoes && !shell_reads;
                settings |= !excluded
                    && !literal
                    && segs.iter().position(|s| state(s)).is_some_and(|at| {
                        let rest = &segs[at + 1..];
                        (rest.is_empty() && !lists)
                            || (state_is(&segs[at], ".git")
                                && rest
                                    .first()
                                    .is_some_and(|f| matches!(f.as_str(), "config" | "hooks")))
                            || (!state_is(&segs[at], ".git")
                                && rest.last().is_some_and(|f| f.starts_with("settings")))
                            || commanded
                    });
            }
        }
    }
    if key {
        Some(Asks::Key)
    } else if settings {
        Some(Asks::Settings)
    } else {
        None
    }
}

/// Whether a word of `command`, its heredocs' text too, is the path of a
/// key (`~/.ssh/id_rsa`, `./.env`, `config/prod.pem`): one with a `/` or
/// that starts with `.` or `~`. A bare word (`grep -n token`) names none.
fn names_a_key(command: &str) -> bool {
    command
        .split(|c: char| {
            c.is_whitespace() || matches!(c, '=' | ';' | '|' | '&' | '(' | ')' | '<' | '>')
        })
        .map(|w| w.trim_matches(|c| matches!(c, '"' | '\'' | '`' | ',')))
        .filter(|w| w.contains('/') || w.starts_with(['.', '~']))
        .any(|w| {
            let w = w.replace('\\', "/");
            let w = w.strip_prefix("./").unwrap_or(&w);
            let w = claude_worktree(w).unwrap_or(w);
            !w.contains(['*', '?', '[', '{', '$']) && crate::context::names_key(w)
        })
}

/// What follows `.claude/worktrees/<name>/` in `path` (`/` separators),
/// empty for the worktree or the folder itself; `None` when `path` is not
/// in one, or may be another place (`..`, a glob or a variable in the
/// worktree's name or after it).
fn claude_worktree(path: &str) -> Option<&str> {
    let lower = path.to_ascii_lowercase();
    let at = if lower.starts_with(".claude/worktrees") {
        0
    } else {
        lower.find("/.claude/worktrees")? + 1
    };
    let after = &path[at + ".claude/worktrees".len()..];
    let rest = match after.strip_prefix('/') {
        Some(rest) => rest,
        None if after.is_empty() => "",
        None => return None,
    };
    let unsafe_part = rest.split('/').any(|seg| seg == "..")
        || rest.contains(['*', '?', '[', '{', '$', '`', '~', '\\']);
    if unsafe_part {
        return None;
    }
    Some(rest.split_once('/').map_or("", |(_, inner)| inner))
}

fn agent_state(path: &Named<'_>) -> bool {
    path.text.replace('\\', "/").split('/').any(|seg| {
        let seg = seg.to_ascii_lowercase();
        crate::protected::AGENT_STATE_IN_HOME.iter().any(|state| {
            if !(path.shell && seg.contains(['*', '?', '[', '{'])) {
                return seg.starts_with(state);
            }
            // A name that starts with the state's: the glob's fixed start
            // and the state's name can be one another's start. Every
            // state's name starts with a dot, which `*` does not match.
            let head = &seg[..seg.find(['*', '?', '[', '{']).unwrap_or(seg.len())];
            seg.starts_with(['[', '{'])
                || (!head.is_empty() && (head.starts_with(state) || state.starts_with(head)))
        })
    })
}

/// Where full access lets a command `cd` (or `-C`) unasked besides the
/// task's folder: a temporary folder (owner, 2026-12-04, ADR 0019): `/tmp`,
/// macOS's `/private/tmp` and per-user `/var/folders/…/T` (where the
/// task's own `TMPDIR` is). Only as written: no `..`, variable (a command
/// may set or unset `$TMPDIR`), wildcard or hidden name after it, and never
/// while Ovra's data, the project's copies or a folder whose rule is
/// stricter may lie in a temporary folder or hold one (a relative path
/// there would be checked against the task's folder).
fn temp_folder(guard: &Guard<'_>, word: &str) -> bool {
    let in_temp = |path: &str| {
        let path = path.trim_end_matches('/');
        temp_rest(path).is_some()
            || TEMP_ROOTS.iter().any(|root| {
                root.strip_prefix(path)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            })
    };
    let data_in_temp = [guard.data_dir, guard.project_copies]
        .into_iter()
        .flatten()
        .any(|path| in_temp(&path.to_string_lossy()))
        || stricter(guard.policy).into_iter().any(in_temp);
    !data_in_temp
        && temp_rest(word).is_some_and(|rest| {
            rest.split('/').filter(|s| !s.is_empty()).all(|seg| {
                seg != ".."
                    && !seg.starts_with('.')
                    && !seg.contains(['*', '?', '[', '{', '$', '`', '\\', '~', '('])
            })
        })
}

/// The temporary folders' roots, and what holds them.
const TEMP_ROOTS: [&str; 4] = [
    "/tmp",
    "/private/tmp",
    "/var/folders",
    "/private/var/folders",
];

/// What follows a temporary folder at the start of `word`: `""` for the
/// folder itself; `None` when `word` starts with none.
pub(crate) fn temp_rest(word: &str) -> Option<&str> {
    let rest = ["/tmp", "/private/tmp"]
        .iter()
        .find_map(|root| word.strip_prefix(root))
        .or_else(|| {
            // `/var/folders/<xx>/<id>/T`, the per-user temporary folder.
            let rest = word
                .strip_prefix("/private/var/folders/")
                .or_else(|| word.strip_prefix("/var/folders/"))?;
            let mut segs = rest.splitn(4, '/');
            let (a, b, t) = (segs.next()?, segs.next()?, segs.next()?);
            let plain =
                |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            (plain(a) && plain(b) && t == "T").then(|| &rest[a.len() + b.len() + 3..])
        })?;
    (rest.is_empty() || rest.starts_with('/')).then_some(rest)
}

/// Whether `word` is a word that, after a `cd` to a temporary folder, may
/// still name a place above it: a `..`, or a hidden glob that may match one
/// (`.*`).
fn may_climb(word: &str) -> bool {
    word.split(|c: char| !(c.is_alphanumeric() || "._-*?[]".contains(c)))
        .any(|t| t == ".." || (t.starts_with('.') && t.contains(['*', '?', '['])))
}

/// Whether `word` is a plain relative folder name (`out`, `build/x`): no
/// dot first, variable, quote, escape or wildcard.
fn plain_below(word: &str) -> bool {
    !word.is_empty()
        && word.split('/').filter(|s| !s.is_empty()).all(|seg| {
            !seg.starts_with('.')
                && seg
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-'))
        })
        && !word.starts_with('/')
}

/// Whether `word` follows a redirect (`> word`, `2>>word`) in `command`.
fn redirected(command: &str, word: &str) -> bool {
    command.match_indices(word).any(|(at, _)| {
        let before = command[..at].trim_end();
        before.ends_with(['>', '<']) || [">|", ">!", ">&"].iter().any(|r| before.ends_with(r))
    })
}

/// Whether `part`, one simple command, links or binds a folder that holds
/// the person's home, Ovra's data, the project's copies or an agent's
/// folder (`ln -s ~ h`, `cp -as`, `mount --bind`): a relative path through
/// the link would reach it unchecked.
fn links_far(guard: &Guard<'_>, part: &[String], work_dir: &Path) -> bool {
    let Some(at) = command_at(part) else {
        return false;
    };
    let names = super::program(&part[at]);
    let is = |n: &str| names.iter().any(|m| m == n);
    let short =
        |w: &str, flag: char| w.starts_with('-') && !w.starts_with("--") && w.contains(flag);
    let args = &part[at + 1..];
    let links = (is("ln") && args.iter().any(|w| short(w, 's') || w == "--symbolic"))
        || (is("cp") && args.iter().any(|w| short(w, 's') || w == "--symbolic-link"))
        || (is("mount")
            && args
                .iter()
                .any(|w| matches!(w.as_str(), "--bind" | "--rbind" | "-B") || w.contains("bind")))
        || is("bindfs");
    // Paths from the input: unseen.
    if links && part[..at].iter().any(|w| w == "xargs") {
        return true;
    }
    // Code that makes a link (`os.symlink`, `fs.symlinkSync`) to a home.
    let homes = |w: &str| {
        ["~", "HOME", "/Users/", "/home/", "expanduser", "homedir"]
            .iter()
            .any(|h| w.contains(h))
    };
    if args
        .iter()
        .any(|w| w.to_ascii_lowercase().contains("symlink") && homes(w))
    {
        return true;
    }
    // A copy of a whole home folder is reached by relative paths after.
    let copies_all = is("cp")
        && args
            .iter()
            .any(|w| short(w, 'R') || short(w, 'r') || short(w, 'a') || w == "--recursive");
    let links = links || copies_all;
    links
        && args.iter().filter(|w| !w.starts_with('-')).any(|w| {
            let named = Named {
                text: w,
                shell: true,
                quoted: false,
            };
            let unix = w.replace('\\', "/");
            let home = unix.trim_end_matches('/');
            matches!(home, "" | "~" | "$HOME" | "${HOME}" | "/Users" | "/home")
                || home
                    .strip_prefix("/Users/")
                    .or_else(|| home.strip_prefix("/home/"))
                    .is_some_and(|name| !name.contains('/'))
                || agent_state(&named)
                || [guard.data_dir, guard.project_copies]
                    .into_iter()
                    .flatten()
                    .any(|far| named.holds(far, work_dir))
        })
}

/// Whether `word`, the program a command runs, is a program of the
/// person's own in Claude's `~/.claude/bin` (owner, 2026-12-04): run
/// unasked; reading or changing it, and the rest of `~/.claude`, still ask.
/// Only as written: `~`, `$HOME` or a full path, no `..`, variable or
/// wildcard after it.
fn claude_bin(word: &str) -> bool {
    let unix = word.replace('\\', "/");
    let rest = ["~/", "$HOME/", "${HOME}/", "/root/"]
        .iter()
        .find_map(|home| unix.strip_prefix(home))
        .or_else(|| {
            // `/Users/<name>/` or `/home/<name>/`: a home folder.
            let rest = unix
                .strip_prefix("/Users/")
                .or_else(|| unix.strip_prefix("/home/"))?;
            let (name, rest) = rest.split_once('/')?;
            let plain = !name.is_empty()
                && !name.starts_with('.')
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-'));
            plain.then_some(rest)
        });
    let Some(rest) = rest else {
        return false;
    };
    let segs: Vec<&str> = rest.split('/').collect();
    let [state, bin, name] = segs.as_slice() else {
        return false;
    };
    super::fold(state) == ".claude"
        && super::fold(bin) == "bin"
        && !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
}

/// Whether `path` names a skill, a command or an agent's description in
/// an agent folder (`.claude/skills/…`, `commands`, `agents`), in any
/// project or at home (owner, 2026-12-04): read unasked under full access;
/// a change still asks. Only as written: no `..`, variable or brace, and
/// no hidden name or glob that may match `..` below the folder.
fn agent_doc(path: &Named<'_>) -> bool {
    let unix = path.text.replace('\\', "/");
    let rest = ["$HOME/", "${HOME}/"]
        .iter()
        .find_map(|home| unix.strip_prefix(home))
        .unwrap_or(&unix);
    if rest.contains(['$', '`', '{', '(']) {
        return false;
    }
    let segs: Vec<&str> = rest
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    if segs.iter().any(|seg| seg.contains("..")) {
        return false;
    }
    let state = |seg: &str| {
        let seg = super::fold(seg);
        seg == ".claude" || seg.starts_with(".claude-")
    };
    let Some(at) = segs.iter().position(|seg| state(seg)) else {
        return false;
    };
    let kind = segs.get(at + 1).map(|k| super::fold(k));
    matches!(kind.as_deref(), Some("skills" | "commands" | "agents"))
        && segs[at + 2..]
            .iter()
            .all(|seg| !seg.starts_with('.') && !(path.shell && seg.starts_with(['[', '{'])))
}

/// Why a command asks: it pushes, names a secret, an agent's settings,
/// Ovra's rules or data or a folder agents may not write, or moves
/// relative paths out of the folder (`cd`, `-C`).
fn always_asks_command(guard: &Guard<'_>, work_dir: &Path, command: &str) -> Option<Asks> {
    // What a substitution prints joins the word around it
    // (`.cl$(echo aude)`, `` .cl`echo aude` ``, `$'\x2eclaude'`): checked
    // once more with each one read as a wildcard, which may match anything.
    // A quoted heredoc's text is a program's (`${d.a}` in JavaScript),
    // checked as code by the first check.
    let (shell, _, _) = heredocs(command);
    let globbed = substitutions_as_stars(&shell, 8);
    always_asks_words(guard, work_dir, command)
        .or_else(|| (globbed != shell).then(|| always_asks_words(guard, work_dir, &globbed))?)
        // Once more without `env`'s assignments, which `shell_words`
        // splits into words that hide the program (`env A=1 ln -s ~ l`).
        .or_else(|| {
            without_env_assignments(command).and_then(|c| always_asks_command(guard, work_dir, &c))
        })
}

/// `command` without the `NAME=value` words that follow an `env` and its
/// options, or `None` when it has none. A value with a space in quotes
/// is cut at the space; this text is only checked, never run.
fn without_env_assignments(command: &str) -> Option<String> {
    let assignment = |token: &str| {
        token.split_once('=').is_some_and(|(name, _)| {
            name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
    };
    let mut out = String::with_capacity(command.len());
    let mut after_env = false;
    let mut changed = false;
    for piece in command.split_inclusive(char::is_whitespace) {
        let token = piece.trim_end();
        if after_env && assignment(token) {
            changed = true;
            continue;
        }
        if !token.is_empty() {
            after_env = super::program(token).iter().any(|n| n == "env")
                || (after_env && token.starts_with('-'));
        } else if piece.contains('\n') {
            after_env = false;
        }
        out.push_str(piece);
    }
    changed.then_some(out)
}

/// [`always_asks_command`] for the words as written. A key or password
/// on the line asks as [`Asks::Key`] only when nothing Ovra itself asks
/// about (a push, a forge tool, leaving the folder) is there too: the
/// person reads the stronger reason, and where a call's reason decides
/// who asks ([`ovras_to_ask`], Claude's auto mode, which today sends a
/// shell command to its classifier before these checks), a token beside
/// a `git push` must not hand the push over.
fn always_asks_words(guard: &Guard<'_>, work_dir: &Path, command: &str) -> Option<Asks> {
    let found = words_ask(guard, work_dir, command, true);
    if found == Some(Asks::Key) {
        return words_ask(guard, work_dir, command, false).or(found);
    }
    found
}

/// [`always_asks_words`], with the checks for keys handed over on the line
/// left out unless `keys`.
fn words_ask(guard: &Guard<'_>, work_dir: &Path, command: &str, keys: bool) -> Option<Asks> {
    // A quoted heredoc a code runner reads (`python3 - <<'EOF'`) is that
    // program's code, checked as `-c` code is; the rest of the command
    // as any command.
    let (shell, codes, files) = heredocs(command);
    let mut parts = shell_words(&shell);
    // A file written here and run in the same command (`cat > s.sh <<'E'
    // … E; sh s.sh`): what it names of keys and agents' settings asks, as
    // in a command (keys are checked in the whole command above). Its
    // relative paths are the file's (an `import '../x'`), not checked.
    let runs_a_file = parts.iter().any(|part| {
        command_at(part).is_some_and(|at| {
            let word = &part[at];
            word.contains('/')
                || super::program(word).iter().any(|n| {
                    TEXT_RUNNERS.contains(&n.as_str())
                        || matches!(
                            n.as_str(),
                            "source"
                                | "."
                                | "deno"
                                | "bun"
                                | "tsx"
                                | "chmod"
                                | "make"
                                | "gmake"
                                | "just"
                                | "npm"
                                | "npx"
                                | "pnpm"
                                | "yarn"
                        )
                })
        })
    });
    // Its pushes and forge tools ask too; its relative paths are its own.
    let pushes_or_forge = |text: &String| {
        always_asks_command(guard, work_dir, text)
            .filter(|a| matches!(a, Asks::Push | Asks::Forge | Asks::CleansIgnored))
    };
    // A push or forge tool in any file first; a key there only on the pass
    // that checks keys, so the rest of the command is read for Ovra's own.
    if runs_a_file
        && let Some(asks) = files.iter().find_map(pushes_or_forge).or_else(|| {
            files.iter().find_map(|text| {
                backstop(&shell_words(text), &[], text).filter(|a| keys || *a != Asks::Key)
            })
        })
    {
        return Some(asks);
    }
    let first_code = parts.len();
    for code in codes {
        parts.push(vec!["python".to_owned(), "-c".to_owned(), code]);
    }
    let words: Vec<&String> = parts.iter().flatten().collect();
    // A password or token given on the line, or a read of the keychain;
    // a word that only names one (`grep -rn token src`) is no secret.
    if keys
        && (parts.iter().any(|part| hands_a_secret(part, command))
            || crate::context::url_with_password(command)
            || names_a_key(command))
    {
        return Some(Asks::Key);
    }
    let programs = |w: &str| super::program(w);
    // Any git push: Ovra's own push asks beyond the task's branch. A
    // forge's own tool acts with the person's login.
    let git = words.iter().any(|w| programs(w).iter().any(|n| n == "git"));
    if git && pushes(&words) {
        return Some(Asks::Push);
    }
    if parts.iter().any(|part| cleans_ignored(part)) {
        return Some(Asks::CleansIgnored);
    }
    let forge = |w: &str| {
        programs(w)
            .iter()
            .any(|n| FORGE_PROGRAMS.contains(&n.as_str()))
    };
    if words.iter().any(|w| forge(w)) {
        return Some(Asks::Forge);
    }
    // The same inside a script's text, where the program is run as a
    // command: `sh -c "git push"`, `perl -e 'system("gh pr merge 1")'`,
    // `subprocess.run(["git", "push"])`. A search's pattern and a commit
    // message are text, unless the shell runs something in them.
    let inner: Vec<Vec<String>> = parts
        .iter()
        .flat_map(|part| {
            let first = part.first().map(|w| programs(w)).unwrap_or_default();
            let search = first.iter().any(|n| SEARCHERS.contains(&n.as_str()));
            let git = first.iter().any(|n| n == "git");
            part.iter().enumerate().filter_map(move |(i, w)| {
                let message =
                    git && i > 0 && matches!(part[i - 1].as_str(), "-m" | "--message" | "--grep");
                // A searcher's preprocessor or pager is a command.
                let runner = i > 0 && matches!(part[i - 1].as_str(), "--pre" | "--pager");
                let runs = w.contains("$(") || w.contains('`');
                (runs || runner || !(search && i > 0 || message)).then_some(w)
            })
        })
        .flat_map(|w| inner_parts(w, 3))
        .collect();
    // `cd ..` inside text a shell or a program runs (not an `echo`'s).
    let run_inner: Vec<Vec<String>> = parts
        .iter()
        // After a runner too (`env -u X sh -c '…'`).
        .filter(|part| {
            part.iter().any(|w| {
                programs(w)
                    .iter()
                    .any(|n| TEXT_RUNNERS.contains(&n.as_str()))
            })
        })
        .flatten()
        .flat_map(|w| inner_parts(w, 3))
        .collect();
    // A password or token handed over in text a shell runs (`sh -c
    // 'deploy --password=x'`, `sh -c 'PGPASSWORD=x psql'`) asks as one on
    // the line does: in the text as it is, and as each level splits it.
    let handed = |part: &Vec<String>| hands_a_secret(part, command);
    if keys
        && (run_inner.iter().any(handed)
            || parts
                .iter()
                .filter(|part| {
                    part.iter().any(|w| {
                        programs(w)
                            .iter()
                            .any(|n| TEXT_RUNNERS.contains(&n.as_str()))
                    })
                })
                .flatten()
                .filter(|w| w.contains(char::is_whitespace))
                .any(|w| shell_words(w).iter().any(handed)))
    {
        return Some(Asks::Key);
    }
    for part in &inner {
        // After a runner, an option's value may come before the program:
        // any later word may be it.
        let runs = part.first().is_some_and(|w| RUNNERS.contains(&w.as_str()));
        let at: Vec<usize> = if runs {
            (1..part.len()).collect()
        } else {
            command_at(part).into_iter().collect()
        };
        for at in at {
            if programs(&part[at]).iter().any(|n| n == "git") && pushes(&part[at..]) {
                return Some(Asks::Push);
            }
            if cleans_ignored(&part[at..]) {
                return Some(Asks::CleansIgnored);
            }
            if forge(&part[at]) {
                return Some(Asks::Forge);
            }
        }
    }
    if parts.iter().any(|part| perl_opens(part)) {
        return Some(Asks::PerlOpens);
    }
    if parts
        .iter()
        .chain(&inner)
        .any(|part| links_far(guard, part, work_dir))
    {
        return Some(Asks::Settings);
    }
    // A glob group or qualifier (bash's `!(x)`, zsh's `(x)`, `x(/)`) may
    // hide a `..` from the checks of a path in an agent's folder.
    let bare: String = command
        .chars()
        .filter(|c| !matches!(c, '"' | '\'' | '\\'))
        .collect();
    let grouped = command
        .char_indices()
        .any(|(at, c)| c == '(' && !command[..at].ends_with('$'));
    if grouped && bare.to_ascii_lowercase().contains(".claude") {
        return Some(Asks::Settings);
    }
    // `CDPATH` makes a relative `cd` go anywhere.
    if command.contains("CDPATH") {
        return Some(Asks::LeavesFolder);
    }
    let outside = |w: &str| {
        w.starts_with(['~', '$', '%'])
            || w.contains(['*', '?', '[', '{'])
            || in_folder(work_dir, Path::new(w)).is_none()
    };
    // A temporary folder is no other folder (owner, 2026-12-04), while
    // nothing in the command may climb out of it again.
    let leaves = |w: &str| outside(w) && !temp_folder(guard, w);
    let moved = |to: &dyn Fn(&str) -> bool| {
        parts
            .iter()
            .chain(&run_inner)
            .any(|part| moves_away(part, to))
    };
    // Once there, every further move names a temporary folder or a plain
    // folder below it.
    let elsewhere = |w: &str| !(temp_folder(guard, w) || plain_below(w));
    if moved(&leaves)
        || (moved(&outside) && (moved(&elsewhere) || words.iter().any(|w| may_climb(w))))
    {
        return Some(Asks::LeavesFolder);
    }
    let dotglob = super::dotglob(command);
    // A relative word with no `..` or variable stays below the folder,
    // whatever its wildcards match.
    let below = |w: &str| {
        !w.starts_with(['/', '\\', '~', '$', '%'])
            && !w.contains(['$', '`'])
            && w.as_bytes().get(1) != Some(&b':')
            && !w
                .replace('\\', "/")
                .split('/')
                .any(|seg| seg == ".." || seg.starts_with(['{', '[']))
    };
    // The commands a shell runs from its text (`sh -c 'cat *'`) name
    // paths as any command does, after a runner too (`sudo sh -c …`).
    let shell_inner: Vec<Vec<String>> = parts
        .iter()
        .filter(|part| {
            part.iter().any(|w| {
                programs(w).iter().any(|n| {
                    matches!(
                        n.as_str(),
                        "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish" | "eval"
                    )
                })
            })
        })
        .flatten()
        .flat_map(|w| inner_parts(w, 3))
        .collect();
    if let Some(asks) = backstop(&parts, &shell_inner, command) {
        return Some(asks);
    }
    parts
        .iter()
        .chain(&shell_inner)
        .flat_map(|whole| {
            // The command a runner starts (`env sed …`) is read as its
            // own; the runner's words are checked as they are.
            let at = command_at(whole).unwrap_or(0);
            let lead = &whole[..at];
            let part = &whole[at..];
            let removes = whole
                .iter()
                .any(|w| programs(w).iter().any(|n| REMOVERS.contains(&n.as_str())))
                || whole
                    .iter()
                    .any(|w| w == "-delete" || w.starts_with("--delete"));
            // A `sed` or `perl` substitution only edits the files the
            // command names, which are checked: its regex and text are
            // no paths (`\{` in it is no wildcard).
            let script = script_word(part).filter(|&i| {
                part.get(i).is_some_and(|w| {
                    substitution(w, command, programs(&part[0]).iter().any(|n| n == "perl"))
                })
            });
            // A program's code (`python3 -c 'x = [1, 2]'`) is checked
            // without its brackets as wildcards; a path in it still is.
            let heredoc = parts[first_code..]
                .iter()
                .any(|code| std::ptr::eq(whole, code));
            let code = if heredoc {
                Some(2)
            } else {
                code_word(part, command).filter(|&i| Some(i) != script)
            };
            let patterns = search_patterns(part, command);
            // A pattern that is a key's name (`grep -e. id_rsa` read wrong)
            // is checked as the key's path.
            let patterns: Vec<usize> = patterns
                .into_iter()
                .filter(|&i| !crate::context::names_key(&part[i].replace('\\', "/")))
                .collect();
            // What a `sed` script reads, writes or runs (`r`, `w`, `e`):
            // checked as written.
            // Every script: each `-e`, and the first word without one; a
            // script on the input (`-f -`) is any text before it.
            let sed = part
                .first()
                .is_some_and(|w| programs(w).iter().any(|n| n == "sed" || n == "gsed"));
            let piped = sed
                && part.windows(2).any(|w| {
                    matches!(w[0].as_str(), "-f" | "--file")
                        && (w[1] == "-" || w[1].starts_with("/dev/"))
                });
            let scripts: Vec<&String> = if !sed {
                Vec::new()
            } else if piped {
                parts.iter().flatten().collect()
            } else {
                (1..part.len())
                    .filter(|&i| matches!(part[i - 1].as_str(), "-e" | "--expression"))
                    .chain(script_word(part))
                    .map(|i| &part[i])
                    .collect()
            };
            let sed_files: Vec<(String, bool, bool, bool, bool)> = scripts
                .into_iter()
                .flat_map(|w| sed_names(w))
                .map(|w| (w, removes, true, true, false))
                .collect();
            let changes = !reads_only(part, command);
            // `ls` shows names, not what files hold.
            let names_only = !changes && programs(&part[0]).iter().all(|n| n == "ls");
            part.iter()
                .enumerate()
                .filter(|(i, _)| Some(*i) != script && !patterns.contains(i))
                // A test's brackets (`[ "$n" -lt 3 ]`): a lone bracket never
                // globs, so it names only itself.
                .filter(|(_, w)| !matches!(w.as_str(), "[" | "[[" | "]" | "]]"))
                // The person's own program in `~/.claude/bin`, run.
                .filter(|(i, w)| !(*i == 0 && claude_bin(w) && !redirected(command, w)))
                .flat_map(|(i, w)| {
                    if Some(i) == code {
                        code_names(w, programs(&part[0]).iter().any(|n| n == "perl"))
                    } else {
                        vec![w.clone()]
                    }
                })
                .map(|w| (w, removes, changes, !literal_args(part), names_only))
                .chain(lead.iter().map(|w| (w.clone(), removes, true, true, false)))
                .chain(sed_files)
                .collect::<Vec<_>>()
        })
        .flat_map(|(w, removes, changes, globs, names_only)| {
            // With `dotglob` (or zsh's `globdots`) a leading `*` matches a
            // hidden name too: `.env` for `*`.
            let dotted = dotglob
                .then(|| super::dotted_glob(&w))
                .flatten()
                .map(|d| (d, removes, changes, globs, names_only));
            std::iter::once((w, removes, changes, globs, names_only)).chain(dotted)
        })
        .find_map(|(w, removes, changes, globs, names_only)| {
            let quoted = !globs && quoted_in(&w, command);
            let word = Named {
                text: &w,
                shell: !quoted,
                quoted,
            };
            always_asks(guard, work_dir, &word, changes, removes, names_only).or_else(|| {
                guard
                    .data_dir
                    .is_some_and(|data| {
                        names_last(&word, data)
                            && outside(&w)
                            && !below(&w)
                            && !(agent_doc(&word) && !names_last_literally(&w, data))
                    })
                    .then_some(Asks::Settings)
            })
        })
}

/// Whether the quoted words of `part`, one simple command, are text to
/// its program and nothing more: a search's pattern, `jq`'s filter, an
/// `echo`. A program that runs text (`sh -c`, `awk`'s `system`, `sed`'s
/// `e`) or globs it (`find -name`, `rg -g`, a git pathspec) is not one.
fn literal_args(part: &[String]) -> bool {
    let program = part.first().map(|w| super::program(w)).unwrap_or_default();
    let reads = program.iter().all(|n| {
        n != "find"
            && n != "sed"
            && (READERS.contains(&n.as_str()) || matches!(n.as_str(), "echo" | "printf"))
    });
    let globbed = part.iter().any(|w| {
        matches!(
            w.as_str(),
            "--include" | "--exclude" | "--exclude-dir" | "--glob" | "-g" | "--iglob" | "--pre"
        )
    });
    !program.is_empty() && reads && !globbed
}

/// Programs that only read the files they name (with none of
/// [`WRITE_FLAGS`]) and write to their output alone.
const READERS: [&str; 30] = [
    "cat",
    "head",
    "tail",
    "less",
    "more",
    "wc",
    "grep",
    "egrep",
    "fgrep",
    "rg",
    "ag",
    "ls",
    "stat",
    "file",
    "diff",
    "cmp",
    "du",
    "tree",
    "jq",
    "cut",
    "nl",
    "md5sum",
    "shasum",
    "sha256sum",
    "readlink",
    "realpath",
    "basename",
    "dirname",
    "find",
    "sed",
];

/// Options with which a [`READERS`] program writes or runs something:
/// `sed -i`, `sort -o`, `find -delete`/`-exec`, `rg --pre`.
const WRITE_FLAGS: [&str; 14] = [
    "-i",
    "--in-place",
    "-o",
    "--output",
    "-delete",
    "-exec",
    "-execdir",
    "-ok",
    "-okdir",
    "-fprint",
    "-fprint0",
    "-fprintf",
    "-fls",
    "--pre",
];

/// Whether `part`, one simple command, only reads the paths it names: its
/// program is one of [`READERS`], with none of [`WRITE_FLAGS`], `sed` only
/// with `-n` and a script of line numbers and `p` (a script may write a
/// file with `w`), and no redirect anywhere in `command` (a `>` it splits
/// off may write any of its words).
fn reads_only(part: &[String], command: &str) -> bool {
    let Some(at) = command_at(part) else {
        return false;
    };
    let names = super::program(&part[at]);
    let reader = names.iter().all(|n| READERS.contains(&n.as_str()));
    let flags = part[at + 1..].iter().any(|w| {
        WRITE_FLAGS.contains(&w.as_str())
            || (w.starts_with("-i") && !w.starts_with("--"))
            || w.starts_with("--in-place")
            || w.starts_with("--output")
    });
    let sed = names.iter().any(|n| n == "sed");
    let sed_reads = || {
        part[at + 1..].iter().any(|w| w == "-n")
            && part[at + 1..]
                .iter()
                .filter(|w| !w.starts_with('-'))
                .take(1)
                .all(|w| {
                    w.chars()
                        .all(|c| c.is_ascii_digit() || matches!(c, ',' | 'p' | ';' | '$'))
                })
    };
    // Redirects that only drop or join output write no file.
    let mut rest = command.to_owned();
    for harmless in [
        "&>/dev/null",
        "2>/dev/null",
        ">/dev/null",
        "> /dev/null",
        "2>&1",
        ">&2",
        "1>&2",
    ] {
        rest = rest.replace(harmless, " ");
    }
    reader && !flags && (!sed || sed_reads()) && !rest.contains('>') && at == 0
}

/// Where the code of `part` is (`python3 -c '…'`, `node -e`, `ruby -e`,
/// `php -r`, Perl's script): only code the shell leaves as it is, in
/// quotes, with no `$(` or backquote.
fn code_word(part: &[String], command: &str) -> Option<usize> {
    let names = super::program(part.first()?);
    let at = if names.iter().any(|n| n == "perl") {
        script_word(part)?
    } else if names
        .iter()
        .any(|n| matches!(n.as_str(), "awk" | "gawk" | "mawk" | "nawk"))
    {
        // The first word that is no option or an option's value.
        let mut i = 1;
        while let Some(w) = part.get(i) {
            match w.as_str() {
                "-F" | "-v" | "-f" => i += 2,
                w if w.starts_with('-') => i += 1,
                _ => break,
            }
        }
        // A program from a file (`-f`) is no code here.
        if part.iter().any(|w| w == "-f") {
            return None;
        }
        i
    } else {
        let flags = CODE_RUNNERS
            .iter()
            .find(|(name, _)| names.iter().any(|n| n == name))?
            .1;
        part.iter().position(|w| flags.contains(&w.as_str()))? + 1
    };
    let word = part.get(at)?;
    (!word.contains("$(") && !word.contains('`') && quoted_in(word, command)).then_some(at)
}

/// What a program's `code` may name, to check as paths: the code with its
/// brackets and braces as spaces (a list or a dict names nothing), and each
/// path in it on its own (a word with a `/`, or one that starts with `.`,
/// `~`, `[` or `{`, but not an index), a bracketed part as `*`, the most
/// it may match as a glob (`~/.cl[a]ude/*`).
fn code_names(code: &str, perl: bool) -> Vec<String> {
    let mut names = vec![code.replace(['[', ']', '{', '}'], " ")];
    let separators = |c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '\'' | '"'
                    | '('
                    | ')'
                    | ','
                    | ';'
                    | '='
                    | '+'
                    | ':'
                    | '<'
                    | '>'
                    | '|'
                    | '&'
                    | '!'
                    | '^'
                    | '%'
                    | '@'
                    | '#'
            )
    };
    // Each string in the code whole (a folder's name may hold a space),
    // and each word of it.
    let mut strings = Vec::new();
    let mut rest = code;
    while let Some(open) = rest.find(['\'', '"', '`']) {
        let quote = &rest[open..=open];
        let after = &rest[open + 1..];
        let Some(close) = after.find(quote) else {
            break;
        };
        strings.push(&after[..close]);
        rest = &after[close + 1..];
    }
    // Outside its strings, code names no path (`d[-1]`, `.items()`, a
    // regex), but Perl's barewords and `<…>` globs may.
    let words: Vec<&str> = if perl {
        code.split(separators).collect()
    } else {
        strings.iter().flat_map(|s| s.split(separators)).collect()
    };
    for token in strings.iter().copied().chain(words) {
        let path = token.contains('/') || token.starts_with(['.', '~', '[', '{']);
        // An index (`[-1]`, `[1:]`, `[0][2]`) names nothing: as a bare `*`
        // it would match every name, keys too. A glob of digits, `-` and
        // `:` alone matches no key, agent or Ovra name either.
        // No `[` inside a group: a range up to it (`[:-[]`) takes letters,
        // and Node and Ruby on a Mac match without case.
        let mut open = false;
        let index = token.starts_with('[')
            && token.chars().all(|c| {
                let ok = c.is_ascii_digit() || matches!(c, '-' | ':' | ']') || (c == '[' && !open);
                open = (open || c == '[') && c != ']';
                ok
            });
        // A pattern with no fixed name left in it (`.*`, `{x}` as `*`)
        // names nothing the program could open without another word,
        // which is checked.
        // A key's bare name in a string (`open('id_rsa')`) is its path.
        if !path && crate::context::names_key(token) {
            names.push(token.to_owned());
        }
        if !path || index {
            continue;
        }
        // Ruby's `Dir.glob` takes `{a}` and `{,}{…}` as their names: each
        // way the braces may read is checked too.
        for variant in std::iter::once(token.to_owned()).chain(brace_variants(token)) {
            let star = bracketed_as_star(&variant);
            // A `[…]` may still spell a name (`[s][e]…`, a range of
            // letters `[:-[]`); a `{…}` reads as its variants.
            let spelled = variant
                .split('[')
                .skip(1)
                .any(|g| g.split(']').next().is_some_and(|g| !g.is_empty()));
            let bare = !spelled && !star.contains(|c: char| !matches!(c, '.' | '*' | '?' | '/'));
            if !bare {
                names.push(star);
            }
        }
    }
    names
}

/// The ways the `{…}` groups of `token` may read, each alternative in
/// turn (`{,x}.env` is `.env` and `x.env`), at most 16; none without one.
fn brace_variants(token: &str) -> Vec<String> {
    let mut variants = vec![String::new()];
    let mut rest = token;
    let mut any = false;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}').map(|c| open + c) else {
            break;
        };
        any = true;
        let before = &rest[..open];
        let alternatives: Vec<&str> = rest[open + 1..close].split(',').collect();
        variants = variants
            .iter()
            .flat_map(|v| alternatives.iter().map(move |a| format!("{v}{before}{a}")))
            .take(16)
            .collect();
        rest = &rest[close + 1..];
    }
    if !any {
        return Vec::new();
    }
    variants.into_iter().map(|v| v + rest).collect()
}

/// `token` with each `[…]` or `{…}` as `*`, and a bracket without its
/// pair dropped.
fn bracketed_as_star(token: &str) -> String {
    let mut out = String::with_capacity(token.len());
    let mut chars = token.chars();
    while let Some(c) = chars.next() {
        let close = match c {
            '[' => ']',
            '{' => '}',
            ']' | '}' => continue,
            c => {
                out.push(c);
                continue;
            }
        };
        let rest = chars.as_str();
        if let Some(end) = rest.find(close) {
            // At a name's start, a group that may match a dot may start a
            // hidden name (`[.]claude`, `{.ssh,x}`, `[!a]`), which `*` alone
            // does not.
            let group = &rest[..end];
            let starts = out.is_empty() || out.ends_with(['/', '\\']);
            // A `[…]` range may take a dot too (`[%-0]`).
            let dot = (c == '[' && group.contains(['.', '-']))
                || group.contains('.')
                || (c == '[' && group.starts_with(['!', '^']))
                || (c == '{'
                    && group
                        .split(',')
                        .any(|alt| alt.is_empty() || alt.starts_with('.')));
            out.push_str(if starts && dot { ".*" } else { "*" });
            chars = rest[end + 1..].chars();
        }
    }
    out
}

/// Whether `word` names `folder`'s own name as written, not by a glob.
fn names_last_literally(word: &str, folder: &Path) -> bool {
    let Some(last) = names(folder).pop() else {
        return false;
    };
    word.replace('\\', "/")
        .split('/')
        .any(|seg| super::fold(seg) == super::fold(&last))
}

/// Whether a word of `part`, one simple command, may name `folder`'s own
/// name: a path with it that the checks could not place (a variable, a
/// folder the shell is not in) may still be in it.
fn names_last(word: &Named<'_>, folder: &Path) -> bool {
    let Some(last) = names(folder).pop() else {
        return false;
    };
    word.text
        .replace('\\', "/")
        .split('/')
        .any(|seg| word.fits(seg, &last))
}

/// Whether `word`, a word of `command`, is only substitutions
/// (`s/regex/text/flags`, joined by `;`) that read and run nothing: no
/// `e` (run as code or a command) or `w` (write a file) flag, in Perl
/// nothing interpolated but capture groups and no code block, and no
/// shell expansion around it (`$(`, a backquote, a wildcard the shell would
/// expand, checked on the word as `command` writes it).
fn substitution(word: &str, command: &str, perl: bool) -> bool {
    let code = ["(?{", "(??{", "@{", "${", "$(", "`"];
    if code.iter().any(|c| word.contains(c)) || !quoted_in(word, command) {
        return false;
    }
    // A name that climbs out of the folder is a path, whatever it looks like.
    if word.split(['/', '\\']).any(|seg| seg == "..") {
        return false;
    }
    // Perl runs code in what a text or regex interpolates (`$x[…]`,
    // `$1{…}`, `@x`) and in a regex's code blocks (`(?{`, `(*{`): only
    // the capture groups `$1`, `$2`, … with nothing after them that
    // subscripts may stand there, and `$` as an anchor before the
    // delimiter or at the end.
    if perl {
        let chars: Vec<char> = word.trim().chars().collect();
        let delim = chars.get(1).copied();
        let mut at = 0;
        while let Some(&c) = chars.get(at) {
            at += 1;
            match c {
                '\\' => at += 1,
                '@' => return false,
                '(' => {
                    let mut next = at;
                    while matches!(chars.get(next), Some('?' | '*')) {
                        next += 1;
                    }
                    if chars.get(next) == Some(&'{') {
                        return false;
                    }
                }
                '$' => match chars.get(at) {
                    None => {}
                    Some(n) if Some(*n) == delim => {}
                    Some(n) if n.is_ascii_digit() => {
                        while chars.get(at).is_some_and(char::is_ascii_digit) {
                            at += 1;
                        }
                        if matches!(chars.get(at), Some('[' | '{' | '-')) {
                            return false;
                        }
                    }
                    Some(_) => return false,
                },
                _ => {}
            }
        }
    }
    let mut chars = word.trim().chars().peekable();
    loop {
        if chars.next() != Some('s') {
            return false;
        }
        let Some(delim) = chars.next().filter(|c| matches!(c, '/' | '|' | '#' | ',')) else {
            return false;
        };
        // The anchor check above knows the first one's delimiter only.
        if perl && Some(delim) != word.trim().chars().nth(1) {
            return false;
        }
        // The regex and the text, each up to the next delimiter that is
        // not escaped; then the flags, up to a `;` and the next one.
        let mut fields = 0;
        let mut escaped = false;
        while fields < 2 {
            match chars.next() {
                None => return false,
                Some(_) if escaped => escaped = false,
                Some('\\') => escaped = true,
                Some(c) if c == delim => fields += 1,
                Some(_) => {}
            }
        }
        while let Some(f) = chars.next_if(|f| *f != ';' && !f.is_whitespace()) {
            if !f.is_ascii_alphanumeric() || matches!(f, 'e' | 'w' | 'W') {
                return false;
            }
        }
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        match chars.next() {
            None => return true,
            Some(';') => while chars.next_if(|c| c.is_whitespace()).is_some() {},
            Some(_) => return false,
        }
        if chars.peek().is_none() {
            return true;
        }
    }
}

/// Whether `part`, one simple command, is git removing ignored files too:
/// `git clean` with `-x` or `-X` (alone or among short options), or
/// `git stash` with `-a` or `--all`.
fn cleans_ignored(part: &[String]) -> bool {
    let Some(at) = command_at(part) else {
        return false;
    };
    if !super::program(&part[at]).iter().any(|n| n == "git") {
        return false;
    }
    let rest = &part[at + 1..];
    // The subcommand: the first word that is not an option of git's own
    // (`-C dir` and `-c key=value` take the next word).
    let mut words = rest.iter().enumerate();
    let sub = loop {
        match words.next() {
            Some((_, w)) if w == "-C" || w == "-c" => {
                words.next();
            }
            Some((_, w)) if w.starts_with('-') => {}
            Some((i, w)) => break Some((i, w.as_str())),
            None => break None,
        }
    };
    let Some((i, sub)) = sub else {
        return false;
    };
    let short = |w: &String, flags: &[char]| {
        w.strip_prefix('-')
            .is_some_and(|f| !f.starts_with('-') && f.contains(flags))
    };
    let options = &rest[i + 1..];
    match sub {
        "clean" => options.iter().any(|w| short(w, &['x', 'X'])),
        "stash" => options
            .iter()
            .any(|w| w == "--all" || (short(w, &['a']) && w.len() == 2)),
        _ => false,
    }
}

/// Whether `words` name a push to git.
fn pushes<S: AsRef<str>>(words: &[S]) -> bool {
    words
        .iter()
        .any(|w| matches!(w.as_ref(), "push" | "send-pack" | "http-push"))
}

/// The first word of `part`, a simple command in a script's text, that
/// is the program it runs: after launchers and keywords (`env`, `exec`,
/// `then`, Perl's `system`), their options, and after `|-` (Perl's
/// `open F, "|-", …`).
fn command_at(part: &[String]) -> Option<usize> {
    if let Some(at) = part.iter().position(|w| w == "|-" || w == "-|") {
        return (at + 1 < part.len()).then_some(at + 1);
    }
    part.iter().position(|w| {
        !(LAUNCHERS.contains(&w.as_str())
            || w.starts_with('-')
            || (!w.is_empty() && w.chars().all(|c| c.is_ascii_digit())))
    })
}

/// `text` with the assignments that start a simple command
/// (`FOO=1 gh pr merge`, `c="git push"; …`) made commands of their own:
/// the value, then `;`, so the program after them starts a command and a
/// value that is a command's text is checked as one.
fn without_assignments(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut chars = text.chars().peekable();
    let mut start = true;
    while let Some(&c) = chars.peek() {
        if start && c.is_whitespace() {
            out.push(c);
            chars.next();
            continue;
        }
        if start && (c.is_ascii_alphabetic() || c == '_') {
            let name: String =
                std::iter::from_fn(|| chars.next_if(|c| c.is_ascii_alphanumeric() || *c == '_'))
                    .collect();
            if chars.next_if_eq(&'=').is_some() {
                // The value, up to a space outside quotes, `$(…)` and
                // backquotes.
                let mut quote = None;
                let mut depth = 0u32;
                while let Some(c) = chars
                    .next_if(|c| quote.is_some() || depth > 0 || !(c.is_whitespace() || *c == ';'))
                {
                    match (quote, c) {
                        // `a\ b`: the space is the value's.
                        (None, '\\') => {
                            out.push(c);
                            if let Some(n) = chars.next() {
                                out.push(n);
                            }
                            continue;
                        }
                        (None, '\'' | '"' | '`') => quote = Some(c),
                        (Some(q), c) if c == q => quote = None,
                        (Some('\''), _) => {}
                        (_, '(') => depth += 1,
                        (_, ')') => depth = depth.saturating_sub(1),
                        _ => {}
                    }
                    out.push(c);
                }
                out.push(';');
                continue;
            }
            out.push_str(&name);
            // After `env` or `sudo`, assignments still come first.
            start =
                RUNNERS.contains(&name.as_str()) && chars.peek().is_some_and(|c| c.is_whitespace());
            continue;
        }
        if start && c == '-' {
            // A runner's option (`env -i`): what follows may still be one.
            while let Some(c) = chars.next_if(|c| !c.is_whitespace()) {
                out.push(c);
            }
            continue;
        }
        chars.next();
        out.push(c);
        start = matches!(c, ';' | '&' | '|' | '(' | '`' | '\n');
    }
    out
}

/// The simple commands a word's text may hold when a program runs it as
/// a command or code (`sh -c`, Perl's `system`, a list of arguments),
/// down to `depth` levels of quoting: a word with a space or a comma,
/// split as the shell splits it, with `,`, `[`, `]`, `{` and `}` as
/// spaces and `!` as a command's end.
fn inner_parts(word: &str, depth: u8) -> Vec<Vec<String>> {
    if depth == 0 || !word.contains(|c: char| c.is_whitespace() || c == ',') {
        return Vec::new();
    }
    // `!` starts a git alias's shell command: a command of its own.
    let text = word
        .replace([',', '[', ']', '{', '}'], " ")
        .replace('!', ";");
    let text = without_assignments(&text);
    let parts = shell_words(&text);
    let deeper: Vec<Vec<String>> = parts
        .iter()
        .flatten()
        .flat_map(|w| inner_parts(w, depth - 1))
        .collect();
    parts.into_iter().chain(deeper).collect()
}

/// Whether `part` runs `perl` (also through `env` or `xargs`) with a
/// name that Perl's `<>` (as `-n` and `-p` use, a two-argument open)
/// would run as a command (`… |`) or open for writing (`>…`, `+<…`): a
/// quoted name the shell leaves as it is.
fn perl_opens(part: &[String]) -> bool {
    let Some(at) = part
        .iter()
        .position(|w| super::program(w).iter().any(|n| n == "perl"))
    else {
        return false;
    };
    let part = &part[at..];
    let script = script_word(part);
    part.iter().enumerate().skip(1).any(|(i, w)| {
        let name = w.trim();
        Some(i) != script
            && !name.starts_with('-')
            && (name.starts_with(['<', '>', '+', '|']) || name.ends_with('|'))
    })
}

/// The words of a `sed` script that may be files or commands: each word
/// of it, and what follows a command that reads, writes or runs (`1r
/// id_rsa`, `$w out`, `e cat x`, a substitution's `w` flag), with or
/// without a space before it.
fn sed_names(script: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    // The words of a command `sed` runs, each a path it may name.
    let words = |text: &str| {
        text.split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    for command in script.split([';', '\n', '}']) {
        let chars: Vec<char> = command.trim_start().chars().collect();
        let mut at = 0;
        // The address: line numbers, `$`, ranges, `/regex/`, `!`.
        while let Some(&c) = chars.get(at) {
            match c {
                '0'..='9' | '$' | ',' | '+' | '~' | '!' | '{' | ' ' | '\t' => at += 1,
                '/' => {
                    at += 1;
                    while let Some(&c) = chars.get(at) {
                        at += 1;
                        match c {
                            '\\' => at += 1,
                            '/' => break,
                            _ => {}
                        }
                    }
                }
                _ => break,
            }
        }
        let rest = |from: usize| chars.get(from..).map(|r| r.iter().collect::<String>());
        match chars.get(at) {
            Some('r' | 'R' | 'w' | 'W') => names.extend(rest(at + 1)),
            Some('e') => {
                let run = rest(at + 1).unwrap_or_default();
                names.extend(words(&run));
                names.push(run);
            }
            Some('s') => {
                // Past the regex and the text to the flags; a `w` there
                // takes the rest as a file.
                let Some(&delim) = chars.get(at + 1) else {
                    continue;
                };
                let mut i = at + 2;
                let mut fields = 0;
                while fields < 2 {
                    match chars.get(i) {
                        None => break,
                        Some('\\') => i += 1,
                        Some(&c) if c == delim => fields += 1,
                        _ => {}
                    }
                    i += 1;
                }
                let flags = chars.get(i..).unwrap_or_default();
                if let Some(w) = flags.iter().position(|&c| c == 'w') {
                    names.extend(rest(i + w + 1));
                }
                // `e` runs the result: any word of the command may be in it.
                if flags.contains(&'e') {
                    for field in command.split(delim) {
                        names.extend(words(field));
                    }
                }
            }
            _ => {}
        }
    }
    names
        .into_iter()
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .collect()
}

/// Where the script of `part`, a `sed` or `perl` command, is: the word
/// after `-e` (`--expression`, Perl's `-E` or an option cluster such as
/// `-pe`), or `sed`'s first word that is no option when it has no `-e`
/// or `-f`. Any other word is a file it reads or edits.
fn script_word(part: &[String]) -> Option<usize> {
    let names = super::program(part.first()?);
    let perl = names.iter().any(|n| n == "perl");
    let sed = names.iter().any(|n| n == "sed" || n == "gsed");
    if !perl && !sed {
        return None;
    }
    let after_e = part.iter().position(|w| {
        w == "-e"
            || (sed && w == "--expression")
            || (perl
                && w.len() > 2
                && w.starts_with('-')
                && (w.ends_with('e') || w.ends_with('E'))
                && w[1..w.len() - 1]
                    .chars()
                    .all(|c| matches!(c, '0'..='9' | 'a' | 'n' | 'l' | 'p' | 's' | 'w')))
            || (perl && w == "-E")
    });
    if let Some(at) = after_e {
        // `-e` may be the last word (`sed -e`git …``, split at the quote).
        return (at + 1 < part.len()).then_some(at + 1);
    }
    if !sed
        || part
            .iter()
            .any(|w| matches!(w.as_str(), "-f" | "--file" | "-l" | "--line-length"))
    {
        return None;
    }
    // macOS `sed -i ''` gives `-i` an empty word.
    part.iter()
        .skip(1)
        .position(|w| !w.starts_with('-') && !w.is_empty())
        .map(|i| i + 1)
}

/// Where the patterns of a search (`grep`, `rg`, …) are in `part`: the
/// first word that is no option, or each after `-e`/`--regexp`. They are
/// text, not paths, though one that is a key's name still asks. None
/// when the patterns come from a file (`-f`) or sit in an option's word
/// (`-e.`), where the next word is a file.
fn search_patterns(part: &[String], command: &str) -> Vec<usize> {
    let names = part.first().map(|w| super::program(w)).unwrap_or_default();
    let Some(program) = names.iter().find(|n| SEARCHERS.contains(&n.as_str())) else {
        return Vec::new();
    };
    // A cluster of short options (`-rne`) takes the next word for its
    // last letter only; `e` or `f` before it takes the rest of the word.
    let short = |w: &str| w.starts_with('-') && !w.starts_with("--") && w.len() > 1;
    // After `--` no word is an option (`grep -- -e x`: `-e` is the pattern).
    let end = part.iter().position(|w| w == "--").unwrap_or(part.len());
    let options = &part[..end];
    let from_file = options
        .iter()
        .skip(1)
        .any(|w| w == "--file" || w.starts_with("--file=") || (short(w) && w.contains('f')));
    let attached = options.iter().skip(1).any(|w| {
        w.starts_with("--regexp=") || (short(w) && w.find('e').is_some_and(|at| at + 1 < w.len()))
    });
    if from_file || attached {
        return Vec::new();
    }
    // Each `-e`'s value, which is never an option itself (`-e -e x`).
    let mut given: Vec<usize> = Vec::new();
    let mut i = 1;
    while i < end.min(part.len()) {
        let w = part[i].as_str();
        if w == "--regexp" || (short(w) && w.ends_with('e')) {
            given.push(i + 1);
            i += 2;
        } else {
            i += 1;
        }
    }
    given.retain(|&i| i < part.len());
    // A word the shell globs that may name a key is a file, whatever
    // option came before it (`--label -e id_rs?`: the `-e` is `--label`'s
    // value); in quotes it is a pattern.
    let file_like = |i: &usize| {
        let w = &part[*i];
        w.contains(['*', '?', '[']) && !quoted_in(w, command) && crate::context::may_name_key(w)
    };
    given.retain(|i| !file_like(i));
    if !given.is_empty() {
        return given;
    }
    // Options that take a value, by program: the value is no pattern.
    let valued = |w: &str| match program.as_str() {
        "rg" => matches!(
            w,
            "-A" | "-B"
                | "-C"
                | "-m"
                | "--max-count"
                | "-g"
                | "--glob"
                | "--iglob"
                | "-t"
                | "--type"
                | "-T"
                | "--type-not"
        ),
        "ag" | "ack" => matches!(w, "-A" | "-B" | "-C" | "-m" | "-G"),
        _ => matches!(
            w,
            "-A" | "-B"
                | "-C"
                | "-m"
                | "--max-count"
                | "--include"
                | "--exclude"
                | "--exclude-dir"
                | "-d"
                | "-D"
        ),
    };
    let mut i = 1;
    while let Some(w) = part.get(i) {
        if i == end {
            return (i + 1 < part.len()).then_some(i + 1).into_iter().collect();
        } else if valued(w) {
            i += 2;
        } else if w.starts_with('-') {
            i += 1;
        } else {
            return Some(i).filter(|i| !file_like(i)).into_iter().collect();
        }
    }
    Vec::new()
}

/// Whether `word` stands in `command` only inside quotes, where the
/// shell expands no wildcard.
fn quoted_in(word: &str, command: &str) -> bool {
    // Each quoted span as the shell reads it (a backslash in double quotes
    // dropped, as `shell_words` does), and the text outside them.
    let mut spans = Vec::new();
    let mut outside = String::new();
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' => {
                let mut span = String::new();
                while let Some(d) = chars.next() {
                    match d {
                        _ if d == c => break,
                        '\\' if c == '"' => span.extend(chars.next()),
                        d => span.push(d),
                    }
                }
                spans.push(span);
                outside.push(' ');
            }
            '\\' => {
                outside.push(c);
                outside.extend(chars.next());
            }
            c => outside.push(c),
        }
    }
    // A copy split by quotes (`.*e""nv`) still globs: while any wildcard
    // stands outside quotes, a word with one is not taken as quoted. A
    // shell's special parameter (`$?`, `$*`) is no wildcard.
    let unquoted = outside.replace("$?", "").replace("$*", "");
    let glob = |t: &str| t.contains(['*', '?', '[']);
    spans.iter().any(|s| s == word) && !outside.contains(word) && !(glob(word) && glob(&unquoted))
}

/// Whether `part`, one simple command, reads relative paths from another
/// folder than the session's: a `cd` (or `pushd`, `chdir`, `popd`) or a
/// folder option (`-C`, `--chdir`, `--directory`, `--cwd`, `--prefix`) to
/// one `outside` it, or a `find` or `fd` that deletes or runs commands
/// from a folder outside it.
fn moves_away(part: &[String], outside: &dyn Fn(&str) -> bool) -> bool {
    let to = |i: usize| part.get(i + 1).map(String::as_str);
    // An escape (`$'\x2e\x2e'`) may spell `..`.
    let away = |t: &str| t.contains(['\\', '\'', '"', '$', '`']) || outside(t);
    let moves = part.iter().enumerate().any(|(i, w)| match w.as_str() {
        "popd" => true,
        // zsh's `cd old new` swaps text in the current folder's path.
        "cd" | "pushd" | "chdir" => {
            to(i).is_none_or(|t| t.starts_with('-') || away(t))
                || part[i + 1..].iter().filter(|w| !w.starts_with('-')).count() > 1
        }
        "-C" | "--chdir" | "--directory" | "--cwd" | "--prefix" => to(i).is_none_or(away),
        _ => false,
    });
    let finds = part.first().is_some_and(|w| {
        super::program(w)
            .iter()
            .any(|n| n == "find" || n == "fd" || n == "fdfind")
    });
    let acts = part.iter().any(|w| {
        matches!(
            w.as_str(),
            "-delete"
                | "-exec"
                | "-execdir"
                | "-ok"
                | "-okdir"
                | "-x"
                | "-X"
                | "--exec"
                | "--exec-batch"
        )
    });
    // A folder `find` starts from names one; a pattern does not.
    let folder = |w: &str| w.starts_with(['/', '~', '$', '%']) || w.contains("..");
    moves || (finds && acts && part[1..].iter().any(|w| folder(w) && outside(w)))
}

/// `command` with the text of the heredocs that only write a file or are
/// a program's code taken out, and that code. A file's text (a test's
/// `import '../cart.js'`) names no path to the shell, and code is checked
/// as `-c` code is. Each must be quoted (`<<'E'`, nothing expanded) and
/// stand on a line of only `mkdir … &&` or `cd … &&` steps and plain
/// words: `cat > file` (or `cat`/`tee` to the output on the first line,
/// before anything could turn the output into commands), or a code runner
/// reading its code (`python3 -`, `node`, `ruby -`). From a line with any
/// other heredoc, or one inside quotes, the rest stays as it is.
fn heredocs(command: &str) -> (String, Vec<String>, Vec<String>) {
    let mut shell = String::new();
    let mut codes = Vec::new();
    let mut files = Vec::new();
    let mut lines = command.split_inclusive('\n');
    let mut first = true;
    while let Some(line) = lines.next() {
        let bare = line.trim_end_matches(['\n', '\r']);
        let open = !balanced(&shell);
        let written = written_text(bare).filter(|_| {
            first
                || (bare.contains('>')
                    && bare
                        .rsplit("&&")
                        .next()
                        .is_some_and(|l| l.trim_start().starts_with("cat ")))
        });
        let code = code_line(bare);
        if open || (bare.contains("<<") && written.is_none() && code.is_none()) {
            shell.push_str(line);
            let rest: Vec<&str> = lines.collect();
            shell.extend(rest.iter().copied());
            // A code runner's quoted heredoc in a line not read here
            // (`true; node <<'EOF'`) is also checked as code: read as
            // shell, its quotes may hide what the code runs.
            if let Some(end) = quoted_end(bare).filter(|_| runs_code_from_heredoc(bare)) {
                let body = rest
                    .iter()
                    .take_while(|l| l.trim_end_matches(['\n', '\r']) != end);
                codes.push(body.copied().collect());
            }
            break;
        }
        first = false;
        shell.push_str(line);
        let (end, tabs) = match (written, &code) {
            (Some(written), _) => written,
            (None, Some(end)) => (end.clone(), false),
            (None, None) => continue,
        };
        let mut text = String::new();
        for body in lines.by_ref() {
            let line = body.trim_end_matches(['\n', '\r']);
            let line = if tabs {
                line.trim_start_matches('\t')
            } else {
                line
            };
            if line == end {
                if !shell.ends_with('\n') {
                    shell.push('\n');
                }
                break;
            }
            text.push_str(body);
        }
        if code.is_some() {
            codes.push(text);
        } else {
            files.push(text);
        }
    }
    (shell, codes, files)
}

/// Whether the program before the first `<<` on `line` (past `-`
/// words) runs code: Python, Node, Ruby, Perl and the like.
fn runs_code_from_heredoc(line: &str) -> bool {
    let before = line.split("<<").next().unwrap_or_default();
    before
        .split(|c: char| c.is_whitespace() || matches!(c, ';' | '&' | '|' | '(' | '`'))
        .rev()
        .find(|w| !w.is_empty() && *w != "-")
        .is_some_and(|w| {
            super::program(w).iter().any(|n| {
                matches!(
                    n.as_str(),
                    "python" | "node" | "nodejs" | "ruby" | "perl" | "php" | "deno" | "bun" | "tsx"
                )
            })
        })
}

/// The end word of the first quoted heredoc on `line` (`<<'EOF'`,
/// `<<-"END"`), wherever it is.
fn quoted_end(line: &str) -> Option<&str> {
    let at = line.find("<<")?;
    let rest = line[at + 2..]
        .trim_start_matches('-')
        .trim_start_matches([' ', '\t']);
    let quote = rest.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
    let end = &rest[1..1 + rest[1..].find(quote)?];
    (!end.is_empty()).then_some(end)
}

/// Whether `text` ends outside any quote, `$(`, `(` or backquote.
fn balanced(text: &str) -> bool {
    let mut chars = text.chars();
    let (mut single, mut double, mut back, mut depth) = (false, false, false, 0u32);
    while let Some(c) = chars.next() {
        match c {
            '\'' if !double => single = !single,
            _ if single => {}
            '\\' => {
                chars.next();
            }
            '"' => double = !double,
            '`' => back = !back,
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    !single && !double && !back && depth == 0
}

/// The end word of a quoted heredoc a code runner reads its code from, on
/// `line`: only `mkdir … &&` or `cd … &&` steps with plain words, then
/// `python3 -`, `node` or `ruby -` (nothing but `-` after it) and
/// `<<'EOF'`.
fn code_line(line: &str) -> Option<String> {
    let mut steps: Vec<&str> = line.split("&&").collect();
    let last = steps.pop()?;
    if !steps.iter().all(|step| plain_step(step)) {
        return None;
    }
    let (program, open) = last.split_once("<<")?;
    let words: Vec<&str> = program.split_whitespace().collect();
    let (name, args) = words.split_first()?;
    // A quote or `$` in the program's name opens text the heredoc may sit in.
    if name.contains(['\'', '"', '\\', '$', '`']) {
        return None;
    }
    let runner = super::program(name)
        .iter()
        .any(|n| matches!(n.as_str(), "python" | "node" | "nodejs" | "ruby"));
    if !runner || !args.iter().all(|a| *a == "-") {
        return None;
    }
    let open = open.trim_start_matches([' ', '\t']);
    let quote = open.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
    let end = open[1..].strip_suffix(quote)?;
    (!end.is_empty() && end.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        .then(|| end.to_owned())
}

/// Whether `step` is `mkdir` or `cd` with plain words.
fn plain_step(step: &str) -> bool {
    let words: Vec<&str> = step.split_whitespace().collect();
    matches!(words.first(), Some(&("mkdir" | "cd"))) && words.iter().all(|w| plain_word(w))
}

/// A word with nothing the shell expands, quotes, joins or redirects.
fn plain_word(w: &str) -> bool {
    !w.is_empty()
        && !w.contains([
            '\'', '"', '#', '&', '|', '<', '>', '{', '}', '$', '`', '(', ')', '\\', ';', '=', '*',
            '?', '[', ']', '~', '!',
        ])
}

/// The end word of the heredoc `line` opens, and whether its lines may
/// start with tabs (`<<-`), when the line is only `mkdir … && ` or
/// `cd … && ` steps, then `cat` or `tee` with plain words and redirects
/// to plain names, and one quoted heredoc.
fn written_text(line: &str) -> Option<(String, bool)> {
    // Bash keeps other spaces inside a word.
    if !line.is_ascii() {
        return None;
    }
    let plain = plain_word;
    let mut steps: Vec<&str> = line.split("&&").collect();
    let last = steps.pop()?;
    if !steps.iter().all(|step| plain_step(step)) {
        return None;
    }
    let at = last.find("<<")?;
    let rest = &last[at + 2..];
    let tabs = rest.starts_with('-');
    let rest = rest
        .strip_prefix('-')
        .unwrap_or(rest)
        .trim_start_matches([' ', '\t']);
    let quote = rest.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
    let close = rest[1..].find(quote)? + 1;
    let end = &rest[1..close];
    if !plain(end) {
        return None;
    }
    // `cat` or `tee`, its options and files, `>`/`>>` to a plain name.
    let around = format!("{} {}", &last[..at], &rest[close + 1..]);
    let around = around.replace(">>", " > ").replace('>', " > ");
    let words: Vec<&str> = around.split_whitespace().collect();
    let program = matches!(words.first(), Some(&("cat" | "tee")));
    let fine = words
        .iter()
        .enumerate()
        .all(|(i, w)| plain(w) || (*w == ">" && words.get(i + 1).is_some_and(|n| plain(n))));
    (program && fine).then(|| (end.to_owned(), tabs))
}

/// `command` as a second check reads it: each command substitution
/// (`$(…)`, `` `…` ``) with text before it in its path segment as a `*`
/// outside quotes, so that segment reads as a glob that may match
/// anything (`.cl$(echo aude)`); one that starts a segment reads as an
/// unknown variable (`$_`) does (`$(pwd)/target`, a known limit of reading
/// text). ANSI-C quoted text (`$'\x2e'`) is decoded, as the shell does.
/// Each substitution's own text follows on a line of its own, read the
/// same way, so a command inside double quotes (`echo "$(rm -rf x)"`) is
/// checked too. Text in single quotes stays as it is.
fn substitutions_as_stars(command: &str, depth: u8) -> String {
    let chars: Vec<char> = command.chars().collect();
    let mut out = String::with_capacity(command.len());
    let mut inner = Vec::new();
    let mut in_double = false;
    // A character that ends a word; a double quote does not.
    let ends = |c: Option<&char>| {
        c.is_none_or(|c| c.is_whitespace() || matches!(c, ';' | '&' | '|' | '(' | ')' | '<' | '>'))
    };
    // Text of its path segment before a substitution (`=` and `:` start
    // a value).
    let glued = |out: &str| {
        let before = out.chars().rev().find(|&c| c != '"');
        !ends(before.as_ref()) && !matches!(before, Some('/' | '=' | ':'))
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let end = match c {
            '\\' => {
                out.extend(&chars[i..(i + 2).min(chars.len())]);
                i += 2;
                continue;
            }
            '\'' if !in_double => {
                let end = chars[i + 1..]
                    .iter()
                    .position(|&d| d == '\'')
                    .map_or(chars.len(), |at| i + 1 + at);
                out.extend(&chars[i..(end + 1).min(chars.len())]);
                i = end + 1;
                continue;
            }
            '$' if !in_double && chars.get(i + 1) == Some(&'\'') => {
                let mut end = i + 2;
                while end < chars.len() && chars[end] != '\'' {
                    end += if chars[end] == '\\' { 2 } else { 1 };
                }
                let inner: String = chars[i + 2..end.min(chars.len())].iter().collect();
                out.push('\'');
                out.push_str(&ansi_c(&inner).replace('\'', "'\\''"));
                out.push('\'');
                i = end + 1;
                continue;
            }
            '$' if chars.get(i + 1) == Some(&'(') => {
                let mut depth = 0usize;
                let mut end = i + 1;
                while end < chars.len() {
                    match chars[end] {
                        '\\' => end += 1,
                        '(' => depth += 1,
                        ')' => {
                            depth = depth.saturating_sub(1);
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    end += 1;
                }
                inner.push(
                    chars[(i + 2).min(end)..end.min(chars.len())]
                        .iter()
                        .collect::<String>(),
                );
                end
            }
            '`' => {
                let mut end = i + 1;
                while end < chars.len() && chars[end] != '`' {
                    end += if chars[end] == '\\' { 2 } else { 1 };
                }
                let text: String = chars[i + 1..end.min(chars.len())].iter().collect();
                inner.push(text.replace("\\`", "`"));
                end
            }
            '"' => {
                in_double = !in_double;
                out.push(c);
                i += 1;
                continue;
            }
            _ => {
                out.push(c);
                i += 1;
                continue;
            }
        };
        // Not joined: an unknown variable's place; its text is on its own
        // line below, so each character is read about once.
        let after = chars.get(end + 1).filter(|&&c| c != '"');
        let alone = !glued(&out) && (ends(after) || after == Some(&'/'));
        out.push_str(match (alone, in_double) {
            (false, true) => "\"*\"",
            (false, false) => "*",
            (true, _) => "$_",
        });
        i = end + 1;
    }
    // Deeper than any real command nests: the text as it is, still read
    // as words.
    for text in inner {
        out.push('\n');
        let text = without_quoted_heredocs(&text);
        if depth == 0 {
            out.push_str(&text);
        } else {
            out.push_str(&substitutions_as_stars(&text, depth - 1));
        }
    }
    out
}

/// `text` without the bodies of its quoted heredocs (`<<'EOF'`,
/// `<<"EOF"`, `<<\EOF`, `<<-'EOF'`), which bash reads as text: a commit
/// message in `"$(cat <<'EOF' … EOF)"` names paths, not commands. A body
/// whose end never comes stays.
fn without_quoted_heredocs(text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut kept = Vec::with_capacity(lines.len());
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        kept.push(line);
        i += 1;
        let Some(at) = line.find("<<") else {
            continue;
        };
        let rest = &line[at + 2..];
        let tabs = rest.starts_with('-');
        let rest = rest.trim_start_matches('-').trim_start_matches([' ', '\t']);
        let word = match rest.chars().next() {
            Some(q @ ('\'' | '"')) => rest[1..].split(q).next(),
            Some('\\') => rest[1..]
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .next(),
            _ => None,
        };
        let Some(word) = word.filter(|w| !w.is_empty()) else {
            continue;
        };
        let ends_here = |l: &&str| {
            if tabs {
                l.trim_start_matches('\t') == word
            } else {
                *l == word
            }
        };
        if let Some(close) = lines[i..].iter().position(ends_here) {
            i += close + 1;
            kept.push(word);
        }
    }
    kept.join("\n")
}

/// The text of `$'…'` as bash reads it: `\xHH`, `\uHHHH`, `\UHHHHHHHH`,
/// octal `\NNN`, `\cX` and the one-letter escapes.
fn ansi_c(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    let number = |chars: &mut std::iter::Peekable<std::str::Chars<'_>>, radix: u32, most: usize| {
        let mut digits = String::new();
        while digits.len() < most
            && let Some(&d) = chars.peek()
            && d.is_digit(radix)
        {
            digits.push(d);
            chars.next();
        }
        u32::from_str_radix(&digits, radix)
            .ok()
            .and_then(char::from_u32)
    };
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let Some(e) = chars.next() else {
            out.push('\\');
            break;
        };
        let decoded = match e {
            'a' => Some('\u{7}'),
            'b' => Some('\u{8}'),
            'e' | 'E' => Some('\u{1b}'),
            'f' => Some('\u{c}'),
            'n' => Some('\n'),
            'r' => Some('\r'),
            't' => Some('\t'),
            'v' => Some('\u{b}'),
            'x' => number(&mut chars, 16, 2),
            'u' => number(&mut chars, 16, 4),
            'U' => number(&mut chars, 16, 8),
            'c' => chars.next().map(|x| char::from((x as u8) & 0x1f)),
            '0'..='7' => {
                let mut digits = String::from(e);
                while digits.len() < 3
                    && let Some(&d) = chars.peek()
                    && d.is_digit(8)
                {
                    digits.push(d);
                    chars.next();
                }
                // Bash keeps the low byte: `\456` is `.`.
                u32::from_str_radix(&digits, 8)
                    .ok()
                    .and_then(|n| char::from_u32(n & 0xff))
            }
            other => Some(other),
        };
        // Bash ends the text at a NUL.
        if decoded == Some('\0') {
            break;
        }
        out.extend(decoded);
    }
    out
}

/// `command` as the shell splits it: simple commands (between `;`, `&`,
/// `|`, `(`, `)`, a backquote or a line end), each a list of words with
/// quotes and backslashes taken away. A `=` ends a word too, so the value
/// of `--file=x` is a word of its own; so do `<` and `>`.
fn shell_words(command: &str) -> Vec<Vec<String>> {
    let mut parts = vec![Vec::new()];
    let mut word = String::new();
    let mut quoted = false;
    let mut chars = command.chars().peekable();
    let end_word = |parts: &mut Vec<Vec<String>>, word: &mut String, quoted: &mut bool| {
        if (!word.is_empty() || *quoted)
            && let Some(part) = parts.last_mut()
        {
            part.push(std::mem::take(word));
        }
        *quoted = false;
    };
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                quoted = true;
                for c in chars.by_ref() {
                    if c == '\'' {
                        break;
                    }
                    word.push(c);
                }
            }
            '"' => {
                quoted = true;
                while let Some(c) = chars.next() {
                    match c {
                        '"' => break,
                        // Bash keeps a backslash before most characters
                        // here; dropping it only names a file the shell
                        // would not open.
                        '\\' => match chars.next() {
                            Some('\n') | None => {}
                            Some(c) => word.push(c),
                        },
                        c => word.push(c),
                    }
                }
            }
            '\\' => match chars.next() {
                Some('\n') | None => {}
                Some(c) => word.push(c),
            },
            ';' | '&' | '|' | '(' | ')' | '`' | '\n' => {
                end_word(&mut parts, &mut word, &mut quoted);
                if parts.last().is_some_and(|p| !p.is_empty()) {
                    parts.push(Vec::new());
                }
            }
            c if c.is_whitespace() || matches!(c, '=' | '<' | '>') => {
                end_word(&mut parts, &mut word, &mut quoted);
            }
            // ANSI-C quoting, `$'…'`: the words inside count.
            '$' if matches!(chars.peek(), Some('\'' | '"')) => {}
            c => word.push(c),
        }
    }
    end_word(&mut parts, &mut word, &mut quoted);
    parts.retain(|p| !p.is_empty());
    parts
}

#[cfg(all(test, unix))]
mod props;
#[cfg(test)]
mod tests;
