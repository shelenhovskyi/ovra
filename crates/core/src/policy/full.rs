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
    /// The copies of the parts of the task the session coordinates, in
    /// Ovra's data: the task's own work, which it may read unasked.
    pub(crate) copies: &'a [PathBuf],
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
}

impl Asks {
    /// One sentence for "Why it asks:".
    pub(crate) fn reason(&self) -> String {
        match self {
            Self::Key => "Full access still asks before keys and passwords.".to_owned(),
            Self::Push => "Full access still asks before a push.".to_owned(),
            Self::Forge => {
                "Full access still asks before gh, hub or glab: they act with your login."
                    .to_owned()
            }
            Self::Settings => {
                "Full access still asks before Ovra's own rules and data and the agent's settings."
                    .to_owned()
            }
            Self::Folder { folder, read_only } => {
                let level = if *read_only {
                    "Read only"
                } else {
                    "Read, ask before writing"
                };
                format!(
                    "This names {folder}, which your folder rule keeps {level}. Full access keeps \
                     folder rules; change it in Settings > Access > Folders."
                )
            }
            Self::LeavesFolder => "Full access still asks when a command leaves the task's \
                 folder first: Ovra cannot tell which files it then names."
                .to_owned(),
            Self::PerlOpens => "Full access still asks when Perl would run a file name as a \
                 command or open it for writing."
                .to_owned(),
            Self::Unknown => "Full access still asks about a tool Ovra does not know.".to_owned(),
        }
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
        };
        match copy {
            Some(copy) => always_asks(guard, copy, &path, false, false),
            None => always_asks(guard, work_dir, &path, changes, removes),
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

/// A path a call names: a tool's path, or a word of a shell command,
/// where `*`, `?`, `[` and `{` are wildcards.
struct Named<'a> {
    text: &'a str,
    shell: bool,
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
) -> Option<Asks> {
    let unix = path.text.replace('\\', "/");
    let bare = unix.strip_prefix("./").unwrap_or(&unix);
    let inside = (!bare.starts_with(['~', '$', '%']))
        .then(|| in_folder(work_dir, Path::new(bare)))
        .flatten();
    let named = inside.clone().unwrap_or_else(|| bare.to_owned());
    let protected = |p: &str| {
        if path.is_glob() {
            crate::protected::may_change(p)
        } else {
            crate::protected::changes(p, None)
        }
    };
    let secret = crate::context::may_name_secret(&named);
    // An agent's settings folder counts as secret as a whole; its
    // `settings.json` is said as settings, its credentials as a key.
    let own_name = named.rsplit('/').next().unwrap_or(&named);
    if secret && !(agent_state(path) && !crate::context::may_name_secret(own_name)) {
        return Some(Asks::Key);
    }
    let settings = secret
        || agent_state(path)
        || guard.data_dir.is_some_and(|data| {
            // Only a task's own copy in Ovra's data frees paths inside
            // it; a folder that holds Ovra's data does not.
            path.reaches(data, work_dir)
                && (inside.is_none() || super::inside(data, work_dir).is_none())
        })
        || (changes
            && inside
                .as_deref()
                .is_some_and(|p| !p.is_empty() && protected(p)))
        || (removes
            && guard
                .data_dir
                .is_some_and(|data| path.holds(data, work_dir)));
    if settings {
        return Some(Asks::Settings);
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

/// Why a command asks: it pushes, names a secret, an agent's settings,
/// Ovra's rules or data or a folder agents may not write, or moves
/// relative paths out of the folder (`cd`, `-C`).
fn always_asks_command(guard: &Guard<'_>, work_dir: &Path, command: &str) -> Option<Asks> {
    if super::offer::refused(command) == Some(crate::protocol::permissions::AlwaysRefused::Secret) {
        return Some(Asks::Key);
    }
    // A quoted heredoc a code runner reads (`python3 - <<'EOF'`) is that
    // program's code, checked as `-c` code is; the rest of the command
    // as any command.
    let heredoc = code_heredoc(command);
    let shell = heredoc
        .as_ref()
        .map_or_else(|| without_written_text(command), |(rest, _)| rest.clone());
    let mut parts = shell_words(&shell);
    let heredoc_part = heredoc.map(|(_, code)| {
        parts.push(vec!["python".to_owned(), "-c".to_owned(), code]);
        parts.len() - 1
    });
    let words: Vec<&String> = parts.iter().flatten().collect();
    let programs = |w: &str| super::program(w);
    // Any git push: Ovra's own push asks beyond the task's branch. A
    // forge's own tool acts with the person's login.
    let git = words.iter().any(|w| programs(w).iter().any(|n| n == "git"));
    if git && pushes(&words) {
        return Some(Asks::Push);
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
        .filter(|part| {
            part.first().is_some_and(|w| {
                programs(w)
                    .iter()
                    .any(|n| TEXT_RUNNERS.contains(&n.as_str()))
            })
        })
        .flatten()
        .flat_map(|w| inner_parts(w, 3))
        .collect();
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
            if forge(&part[at]) {
                return Some(Asks::Forge);
            }
        }
    }
    if parts.iter().any(|part| perl_opens(part)) {
        return Some(Asks::PerlOpens);
    }
    let outside = |w: &str| {
        w.starts_with(['~', '$', '%'])
            || w.contains(['*', '?', '[', '{'])
            || in_folder(work_dir, Path::new(w)).is_none()
    };
    if parts
        .iter()
        .chain(&run_inner)
        .any(|part| moves_away(part, &outside))
    {
        return Some(Asks::LeavesFolder);
    }
    parts
        .iter()
        .flat_map(|part| {
            let removes = part
                .iter()
                .any(|w| programs(w).iter().any(|n| REMOVERS.contains(&n.as_str())))
                || part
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
            let heredoc = heredoc_part.is_some_and(|at| std::ptr::eq(part, &parts[at]));
            let code = if heredoc {
                Some(2)
            } else {
                code_word(part, command).filter(|&i| Some(i) != script)
            };
            part.iter()
                .enumerate()
                .filter(|(i, _)| Some(*i) != script)
                .flat_map(|(i, w)| {
                    if Some(i) == code {
                        code_names(w)
                    } else {
                        vec![w.clone()]
                    }
                })
                .map(|w| (w, removes))
                .collect::<Vec<_>>()
        })
        .find_map(|(w, removes)| {
            let word = Named {
                text: &w,
                shell: true,
            };
            always_asks(guard, work_dir, &word, true, removes).or_else(|| {
                guard
                    .data_dir
                    .is_some_and(|data| names_last(&word, data) && outside(&w))
                    .then_some(Asks::Settings)
            })
        })
}

/// Where the code of `part` is (`python3 -c '…'`, `node -e`, `ruby -e`,
/// `php -r`, Perl's script): only code the shell leaves as it is, in
/// quotes, with no `$(` or backquote.
fn code_word(part: &[String], command: &str) -> Option<usize> {
    let names = super::program(part.first()?);
    let at = if names.iter().any(|n| n == "perl") {
        script_word(part)?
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
fn code_names(code: &str) -> Vec<String> {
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
    while let Some(open) = rest.find(['\'', '"']) {
        let quote = &rest[open..=open];
        let after = &rest[open + 1..];
        let Some(close) = after.find(quote) else {
            break;
        };
        strings.push(&after[..close]);
        rest = &after[close + 1..];
    }
    for token in strings.into_iter().chain(code.split(separators)) {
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
        if path && !index {
            names.push(bracketed_as_star(token));
        }
    }
    names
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
                || (c == '{' && group.split(',').any(|alt| alt.starts_with('.')));
            out.push_str(if starts && dot { ".*" } else { "*" });
            chars = rest[end + 1..].chars();
        }
    }
    out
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
        return Some(at + 1);
    }
    if !sed
        || part
            .iter()
            .any(|w| matches!(w.as_str(), "-f" | "--file" | "-l" | "--line-length"))
    {
        return None;
    }
    part.iter()
        .skip(1)
        .position(|w| !w.starts_with('-'))
        .map(|i| i + 1)
}

/// Whether `word` stands in `command` only inside quotes, where the
/// shell expands no wildcard.
fn quoted_in(word: &str, command: &str) -> bool {
    let quoted = command.matches(&format!("'{word}'")).count()
        + command.matches(&format!("\"{word}\"")).count();
    quoted > 0 && quoted == command.matches(word).count()
}

/// Whether `part`, one simple command, reads relative paths from another
/// folder than the session's: a `cd` (or `pushd`, `chdir`, `popd`) or a
/// folder option (`-C`, `--chdir`, `--directory`, `--cwd`, `--prefix`) to
/// one `outside` it, or a `find` or `fd` that deletes or runs commands
/// from a folder outside it.
fn moves_away(part: &[String], outside: &dyn Fn(&str) -> bool) -> bool {
    let to = |i: usize| part.get(i + 1).map(String::as_str);
    let moves = part.iter().enumerate().any(|(i, w)| match w.as_str() {
        "popd" => true,
        "cd" | "pushd" | "chdir" => to(i).is_none_or(|t| t.starts_with('-') || outside(t)),
        "-C" | "--chdir" | "--directory" | "--cwd" | "--prefix" => to(i).is_none_or(outside),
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

/// `command` without the text of its heredoc when that only writes a
/// file: a quoted one (`<<'E'`, no expansion in it) of a `cat` or `tee`
/// on the command's first line, which holds nothing else but `mkdir` or
/// `cd` before it and plain words. A file an agent writes that way (a
/// test's `import '../cart.js'`) names no path to the shell. Any other
/// heredoc stays, as its text may be run or expanded.
fn without_written_text(command: &str) -> String {
    let mut lines = command.split_inclusive('\n');
    let Some(first) = lines.next() else {
        return String::new();
    };
    let Some((end, tabs)) = written_text(first.trim_end_matches(['\n', '\r'])) else {
        return command.to_owned();
    };
    let mut kept = format!("{first}\n");
    for body in lines.by_ref() {
        let body = body.trim_end_matches(['\n', '\r']);
        let body = if tabs {
            body.trim_start_matches('\t')
        } else {
            body
        };
        if body == end {
            break;
        }
    }
    kept.extend(lines);
    kept
}

/// `command` without its heredoc's text, and that text, when its first
/// line is only a code runner reading its code from the input (`python3 -`,
/// `node`, `ruby -`) and a quoted heredoc (`<<'EOF'`, nothing expanded).
fn code_heredoc(command: &str) -> Option<(String, String)> {
    let (first, body) = command.split_once('\n')?;
    let first = first.trim_end_matches('\r');
    let (program, open) = first.split_once("<<")?;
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
    if end.is_empty() || !end.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let mut code = String::new();
    let mut lines = body.split_inclusive('\n');
    for line in lines.by_ref() {
        if line.trim_end_matches(['\n', '\r']) == end {
            return Some((format!("{first}\n{}", lines.collect::<String>()), code));
        }
        code.push_str(line);
    }
    None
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
    // Plain words: nothing the shell expands, quotes, joins or redirects.
    let plain = |w: &str| {
        !w.is_empty()
            && !w.contains([
                '\'', '"', '#', '&', '|', '<', '>', '{', '}', '$', '`', '(', ')', '\\', ';', '=',
                '*', '?', '[', ']', '~', '!',
            ])
    };
    let mut steps: Vec<&str> = line.split("&&").collect();
    let last = steps.pop()?;
    for step in steps {
        let words: Vec<&str> = step.split_whitespace().collect();
        let ok = matches!(words.first(), Some(&("mkdir" | "cd"))) && words.iter().all(|w| plain(w));
        if !ok {
            return None;
        }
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

#[cfg(test)]
mod tests;
