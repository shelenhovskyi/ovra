//! Quiet mode (ADR 0015, `docs/specs/security.md`): with it on, a call no
//! project rule decides runs without a question when the sandbox would
//! contain it.

use std::path::Path;

use crate::protocol::agents::{SandboxNetwork, SandboxReport, SessionMode, ToolCall, ToolKind};
use crate::protocol::policy::{Policy, PolicyAction};

/// What the audit log names as the rule that decided a quiet call.
pub(crate) const QUIET_RULE: &str = "quiet mode";

/// The start of the names of sandboxes Ovra trusts to contain a mistake:
/// Linux's and the Mac's (owner, 2026-12-05: Seatbelt passed the attack
/// tests on the owner's Mac; ADR 0032). The Windows one joins once its
/// network gaps close.
const QUIET_SANDBOXES: [&str; 2] = ["bubblewrap", "Seatbelt"];

/// Whether quiet mode can apply under the sandbox called `name`: what the
/// setup check tells the Safety pane, so the two cannot drift.
pub(crate) fn trusts_sandbox(name: &str) -> bool {
    QUIET_SANDBOXES.iter().any(|start| name.starts_with(start))
}

/// Git's subcommands that only read. Any other may change git state.
pub(super) const GIT_READS: [&str; 25] = [
    "status",
    "diff",
    "log",
    "show",
    "blame",
    "grep",
    "ls-files",
    "ls-tree",
    "rev-parse",
    "rev-list",
    "describe",
    "shortlog",
    "cat-file",
    "show-ref",
    "merge-base",
    "name-rev",
    "for-each-ref",
    "diff-tree",
    "diff-files",
    "diff-index",
    "check-ignore",
    "check-attr",
    "count-objects",
    "help",
    "version",
];

/// Shell syntax that hides what runs: the check below cannot see inside.
const HIDDEN: [&str; 4] = ["`", "$(", "<(", ">("];

/// File tools whose deny and ask rules quiet mode honours for every call
/// that reads or names a path, whatever its tool: a `Read(.env)` deny must
/// also keep a quiet `Grep` or `cat` off `.env`.
const PATH_TOOLS: [&str; 6] = [
    "Read",
    "NotebookRead",
    "Edit",
    "MultiEdit",
    "Write",
    "NotebookEdit",
];

/// Whether `sandbox` is one quiet mode trusts to contain a mistake.
pub(crate) fn trusted(sandbox: Option<&SandboxReport>) -> bool {
    sandbox.is_some_and(|s| s.network != SandboxNetwork::Open && trusts_sandbox(&s.name))
}

/// The paths a quiet call outside a trusted sandbox reaches, relative to
/// `work_dir`, for a check through links (`FsService::stay_inside`);
/// `None` when they cannot be checked (a glob, a path outside), so it
/// asks.
pub(crate) fn reached(work_dir: &Path, call: &ToolCall) -> Option<Vec<String>> {
    // `..` after a link climbs from where the link leads, not from where
    // the text says: such a call asks.
    let climbs = |text: &str| text.split(['/', '\\']).any(|seg| seg == "..");
    let paths = match call.kind {
        ToolKind::Execute => {
            // `reads.rs` refuses a `..` in any word, after quotes. Another
            // command runs quietly only after the person's second press
            // (AC6), which takes what it may reach through links.
            let command = call.command.as_deref()?;
            let Some(words) = super::reads::read_paths(work_dir, command) else {
                let plain = !command.contains(['*', '?', '[', '{']);
                return (plain && unsandboxed_command(work_dir, command)).then(Vec::new);
            };
            // A glob the shell expands cannot be followed; a pattern the
            // program reads (`--include=*.rs`) names no file of its own.
            let globbed = |w: &super::reads::ReadPath| w.path.contains(['*', '?', '[']);
            if words.iter().any(|w| w.operand && globbed(w)) {
                return None;
            }
            words
                .into_iter()
                .filter(|w| !globbed(w))
                .map(|w| w.path)
                .collect()
        }
        ToolKind::Search if call.paths.is_empty() => vec![String::new()],
        ToolKind::Read | ToolKind::Search | ToolKind::Edit | ToolKind::Delete | ToolKind::Move => {
            if call.paths.iter().any(|p| climbs(p)) {
                return None;
            }
            call.paths
                .iter()
                .map(|p| as_written_in(work_dir, p))
                .collect::<Option<Vec<_>>>()?
        }
        _ => Vec::new(),
    };
    (!paths.iter().any(|p| p.contains(['*', '?', '[']))).then_some(paths)
}

/// Whether the shell or the runtime may expand `path` to another one, the
/// home folder among them. `%NAME%` is a variable only to Windows' shells:
/// elsewhere it is text (git's `--format='%h %s'`, a folder `a%20b`), and
/// the person's file rules must still find such a path. (A Linux core that
/// starts `cmd.exe` through WSL is the sandbox's to contain.)
fn expands(path: &str) -> bool {
    path.starts_with('~') || path.contains('$') || (cfg!(windows) && path.contains('%'))
}

/// `path` relative to `work_dir` as written (not folded: the disk check
/// must find the name the call uses), if it stays inside.
fn as_written_in(work_dir: &Path, path: &str) -> Option<String> {
    if expands(path) {
        return None;
    }
    let below = super::as_written(work_dir, &Path::new(path).join("x"))?;
    Some(below.strip_suffix('x')?.trim_end_matches('/').to_owned())
}

/// Whether quiet mode allows `call` of `tool` in a session of `mode` in
/// `work_dir`, run as `sandbox` says, under `policy`.
pub(crate) fn allows(
    policy: &Policy,
    tool: &str,
    call: &ToolCall,
    work_dir: &Path,
    sandbox: Option<&SandboxReport>,
    mode: SessionMode,
) -> bool {
    let trusted = trusted(sandbox);
    // Without a sandbox the person's opt-in, narrowed: nothing that can
    // reach past the work dir or the network on its own
    // (`docs/specs/unsandboxed-rules.md`).
    let unsandboxed = !trusted && policy.unsandboxed;
    if !(trusted || unsandboxed) || tool.starts_with("mcp__") {
        return false;
    }
    // Reads inside the folder never ask, at any level (ADR 0019): with
    // quiet mode off only they run; the checks below still hold for them.
    // Until a search skips secret files one by one, a tool or command that
    // may read a whole folder's contents still asks here: only named files
    // are read, and file names listed.
    let reads_only = call.kind == ToolKind::Read
        || (call.kind == ToolKind::Search && matches!(tool, "Glob" | "LS"));
    if !policy.quiet && !reads_only {
        return false;
    }
    // Changes and commands only in a worktree: in the person's checkout
    // (direct) their own tools may run an edit before any review, and a
    // research session changes nothing.
    let own_copy = mode == SessionMode::Isolated;
    let held = |paths: &[String]| held(policy, work_dir, paths);
    match call.kind {
        ToolKind::Read => {
            !call.paths.is_empty()
                && call.paths.iter().all(|p| kept_in(work_dir, p))
                && !held(&call.paths)
        }
        ToolKind::Search => {
            call.paths.iter().all(|p| kept_in(work_dir, p))
                && !held(&call.paths)
                && !searches_held(policy, work_dir, &call.paths)
        }
        ToolKind::Edit | ToolKind::Delete | ToolKind::Move => {
            own_copy
                && edits(work_dir, call)
                && !held(&call.paths)
                && !((policy.ask_commands || unsandboxed) && changes_commands(work_dir, call))
        }
        ToolKind::Execute => call.command.as_deref().is_some_and(|c| {
            // A command that only reads is a read, in any mode and level;
            // the person's file rules hold for every path it may read, a
            // folder it searches, or a glob they cannot follow.
            if super::reads::read_paths(work_dir, c).is_some() {
                return reads_open(policy, work_dir, c);
            }
            own_copy
                && !policy.ask_commands
                && (!unsandboxed
                    || (policy.unsandboxed_commands && unsandboxed_command(work_dir, c)))
                && command(work_dir, c)
                && !held(&dotted(c, words(c).iter().map(|w| bare(w)).collect()))
        }),
        ToolKind::Fetch => {
            !policy.ask_commands && !unsandboxed && call.url.as_deref().is_some_and(fetch)
        }
        ToolKind::Think | ToolKind::Subagent => true,
        ToolKind::Other => false,
    }
}

/// Keys and passwords always ask (ADR 0019), whatever rules allow; so does
/// what a deny or ask rule of a file tool covers.
fn held(policy: &Policy, work_dir: &Path, paths: &[String]) -> bool {
    held_by_rule(policy, work_dir, paths)
        || paths.iter().any(|p| {
            let path = relative(work_dir, p).unwrap_or_else(|| p.replace('\\', "/"));
            crate::context::may_name_secret(&path)
        })
}

/// Whether `command` only reads inside `work_dir` (`reads.rs`) and the
/// person's file rules hold for none of what it may read: no path a key
/// file or a deny or ask rule names, no folder it searches that such a
/// rule reaches into, and no glob the shell expands while file rules
/// exist. A read, decided as a `Read` is, wherever a command that only
/// reads may run unasked.
pub(crate) fn reads_open(policy: &Policy, work_dir: &Path, command: &str) -> bool {
    let Some(read) = super::reads::read_paths(work_dir, command) else {
        return false;
    };
    let paths = dotted(command, read.into_iter().map(|r| r.path).collect());
    let globbed = paths.iter().any(|p| p.contains(['*', '?', '[']));
    !held(policy, work_dir, &paths)
        && !searches_held(policy, work_dir, &paths)
        && !(globbed && has_file_rules(policy))
}

/// Whether any deny or ask rule of a file tool exists.
fn has_file_rules(policy: &Policy) -> bool {
    policy
        .rules
        .iter()
        .any(|r| r.action != PolicyAction::Auto && PATH_TOOLS.contains(&r.tool.as_str()))
}

/// Whether a deny or ask rule of a file tool covers one of `paths` (or
/// every call, without a match).
fn held_by_rule(policy: &Policy, work_dir: &Path, paths: &[String]) -> bool {
    policy
        .rules
        .iter()
        .filter(|r| r.action != PolicyAction::Auto && PATH_TOOLS.contains(&r.tool.as_str()))
        .any(|rule| match &rule.pattern {
            None => true,
            Some(pattern) => paths.iter().any(|path| {
                path.split('=').any(|part| {
                    relative(work_dir, part)
                        .is_some_and(|p| !p.is_empty() && super::glob(pattern, &p))
                })
            }),
        })
}

/// Whether a search may look into files a deny or ask rule of a file tool
/// holds: it covers the whole folder, a folder above what a rule names
/// (`src` for `src/keys/**`), or one its glob reaches (any for `**/.env`).
/// `paths`, and with `dotglob` (or zsh's `globdots`) in `command` each
/// that starts with `*` or `?` as a hidden name too: `.env` for `*`.
fn dotted(command: &str, mut paths: Vec<String>) -> Vec<String> {
    if super::dotglob(command) {
        let hidden: Vec<String> = paths.iter().filter_map(|p| super::dotted_glob(p)).collect();
        paths.extend(hidden);
    }
    paths
}

fn searches_held(policy: &Policy, work_dir: &Path, paths: &[String]) -> bool {
    let folders: Vec<String> = if paths.is_empty() {
        vec![String::new()]
    } else {
        paths.iter().filter_map(|p| relative(work_dir, p)).collect()
    };
    policy
        .rules
        .iter()
        .filter(|r| r.action != PolicyAction::Auto && PATH_TOOLS.contains(&r.tool.as_str()))
        .any(|rule| {
            // The rule's folders before its first glob character.
            let named: Vec<&str> = rule
                .pattern
                .as_deref()
                .unwrap_or("")
                .split('/')
                .filter(|s| !s.is_empty() && *s != ".")
                .take_while(|s| !s.contains(['*', '?', '[']))
                .collect();
            let globbed = rule
                .pattern
                .as_deref()
                .is_none_or(|p| p.contains(['*', '?', '[']));
            folders.iter().any(|folder| {
                let folder: Vec<&str> = folder.split('/').filter(|s| !s.is_empty()).collect();
                let same = folder
                    .iter()
                    .zip(&named)
                    .all(|(a, b)| super::fold(a) == super::fold(b));
                // Above what the rule names, or below it where its glob
                // still reaches.
                same && (folder.len() <= named.len() || globbed)
            })
        })
}

/// A command's words, with the shell's joins and redirections as
/// separators too, so `a;git push` and `x>CLAUDE.md` show their parts.
fn words(command: &str) -> Vec<&str> {
    command
        .split(|c: char| c.is_whitespace() || matches!(c, ';' | '&' | '|' | '<' | '>' | '(' | ')'))
        .filter(|w| !w.is_empty())
        .collect()
}

/// A word without quotes and backslashes.
fn bare(word: &str) -> String {
    word.chars()
        .filter(|c| !matches!(c, '"' | '\'' | '\\'))
        .collect()
}

/// Whether `path` is inside `work_dir`, or the folder itself, not
/// protected, marked in reviews or in git's folder.
fn kept_in(work_dir: &Path, path: &str) -> bool {
    relative(work_dir, path)
        .is_some_and(|p| p.is_empty() || !(crate::protected::changes(&p, None) || in_git(&p)))
}

/// `path` relative to `work_dir` (empty for the folder itself), if it
/// stays inside.
fn relative(work_dir: &Path, path: &str) -> Option<String> {
    // The runtime or the shell may expand these to the home folder, where
    // the agent's own login lives.
    if expands(path) {
        return None;
    }
    let below = super::inside(work_dir, &Path::new(path).join("x"))?;
    let path = below.strip_suffix('x')?;
    Some(path.trim_end_matches('/').to_owned())
}

fn edits(work_dir: &Path, call: &ToolCall) -> bool {
    !call.paths.is_empty()
        && call.paths.iter().all(|path| {
            super::inside(work_dir, Path::new(path)).is_some_and(|p| {
                !crate::protected::changes(&p, None) && !super::short_name(&p) && !in_git(&p)
            })
        })
}

/// Whether an edit changes what commands run (`package.json`, a
/// `Makefile`, CI workflows, as "Always allow" never covers): asking before
/// commands then asks before these edits too, so an allowed command runs
/// only what the person saw.
fn changes_commands(work_dir: &Path, call: &ToolCall) -> bool {
    call.paths.iter().any(|path| {
        super::inside(work_dir, Path::new(path)).is_none_or(|p| super::runs_commands(&p))
    })
}

/// Whether a part of `path` is git's own folder, as Windows also names it
/// (trailing dots and spaces dropped, `git~1`).
fn in_git(path: &str) -> bool {
    path.split(['/', '\\']).any(|part| {
        let part = part.trim_end_matches(['.', ' ']).to_ascii_lowercase();
        part == ".git" || part.starts_with("git~")
    })
}

/// Whether a path relative to the work dir is one agents never read
/// quietly: protected, git's own folder, or an agent's login.
pub(super) fn kept_out(relative: &str) -> bool {
    let login = relative.split('/').any(|seg| {
        let seg = seg.to_ascii_lowercase();
        crate::protected::AGENT_STATE_IN_HOME
            .iter()
            .any(|state| seg.starts_with(state))
    });
    login || crate::protected::changes(relative, None) || in_git(relative)
}

/// Whether a command only does what the sandbox contains: nothing hidden,
/// git only reading, no protected path, home folder or agent login named.
fn command(work_dir: &Path, command: &str) -> bool {
    let command = &without_written_text(command);
    if HIDDEN.iter().any(|h| command.contains(h)) {
        return false;
    }
    let words = words(command);
    let names_kept_out = words.iter().any(|w| {
        w.split('=').any(|part| {
            let bare = bare(part);
            let bare = bare.strip_prefix("./").unwrap_or(&bare);
            let named = |path: &str| crate::protected::changes(path, None) || in_git(path);
            // `~`, variables and globs from `/` reach the home folder and
            // the agent's login under names this check never sees.
            let home =
                expands(bare) || (bare.starts_with('/') && bare.contains(['*', '?', '[', '{']));
            let login = bare.split('/').any(|seg| {
                let seg = seg.to_ascii_lowercase();
                // `.claude-work` too: the sandbox keeps every account
                // folder named so as agent state, and its login readable.
                crate::protected::AGENT_STATE_IN_HOME
                    .iter()
                    .any(|state| seg.starts_with(state))
            });
            home || login || named(bare) || relative(work_dir, bare).is_some_and(|p| named(&p))
        })
    });
    !names_kept_out && git_reads_only(&words)
}

/// `command` without the text of the here-documents it starts with, each
/// one only `cat` writing a file (`cat > a.py <<'EOF'`): with its delimiter
/// quoted, the shell expands nothing in it, so a backtick there is text,
/// not a command. Only blocks from the first line on count, one after
/// another, so no earlier line can set up quotes, functions, `PATH` or a
/// continuation that changes what a block means; everything after the last
/// end line is checked as usual (stricter on purpose than `full::heredocs`,
/// which Full access uses). A command with a control character other
/// than newline and tab, or without an end line, stays whole.
fn without_written_text(command: &str) -> String {
    if command
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return command.to_owned();
    }
    let mut out = String::with_capacity(command.len());
    let mut lines = command.split('\n').peekable();
    while let Some((end, tabs)) = lines.peek().and_then(|line| written_heredoc(line)) {
        out.push_str(lines.next().unwrap_or_default());
        out.push('\n');
        let ended = lines.by_ref().any(|body| {
            let body = if tabs {
                body.trim_start_matches('\t')
            } else {
                body
            };
            body == end
        });
        if !ended {
            return command.to_owned();
        }
        out.push_str(end);
        out.push('\n');
    }
    out.push_str(&lines.collect::<Vec<_>>().join("\n"));
    out
}

/// The end line of `line`'s here-document, and whether leading tabs are
/// cut from its lines (`<<-`), when `line` is exactly `cat`, one redirect
/// to a plainly named file and one here-document with a quoted delimiter.
fn written_heredoc(line: &str) -> Option<(&str, bool)> {
    if !line.is_ascii() {
        return None;
    }
    let mut tokens = line.split([' ', '\t']).filter(|t| !t.is_empty());
    if tokens.next()? != "cat" {
        return None;
    }
    let (mut target, mut heredoc) = (None, None);
    let mut rest: Vec<&str> = tokens.collect();
    rest.reverse();
    while let Some(token) = rest.pop() {
        if let Some(op) = token.strip_prefix("<<") {
            if heredoc.is_some() {
                return None;
            }
            heredoc = Some(if op.is_empty() { rest.pop()? } else { op });
        } else {
            let file = token
                .strip_prefix(">>")
                .or_else(|| token.strip_prefix('>'))?;
            if target.is_some() {
                return None;
            }
            target = Some(if file.is_empty() { rest.pop()? } else { file });
        }
    }
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/');
    if !target?.chars().all(plain) {
        return None;
    }
    let op = heredoc?;
    let (op, tabs) = op.strip_prefix('-').map_or((op, false), |op| (op, true));
    let end = op
        .strip_prefix('\'')
        .and_then(|d| d.strip_suffix('\''))
        .or_else(|| op.strip_prefix('"').and_then(|d| d.strip_suffix('"')))?;
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    (!end.is_empty() && end.chars().all(word)).then_some((end, tabs))
}

/// What Work alone runs without a sandbox, after the person's second press
/// (ADR 0019, AC6): no command "Always allow" never offers (installs,
/// network, interpreters, deletes, git writes, secrets) and none that
/// names a path outside the work dir.
fn unsandboxed_command(work_dir: &Path, command: &str) -> bool {
    let outside = words(command).iter().any(|w| {
        w.split('=').any(|part| {
            let bare = bare(part);
            bare.split(['/', '\\']).any(|seg| seg == "..")
                || ((Path::new(&bare).is_absolute() || bare.starts_with('/'))
                    && relative(work_dir, &bare).is_none())
        })
    });
    // One command "Always allow" could cover (no joins, redirects,
    // assignments, runners), none it never offers, and no `cd`, after
    // which the agent's shell would run the next call elsewhere.
    let moves = words(command)
        .iter()
        .any(|w| matches!(bare(w).as_str(), "cd" | "pushd" | "popd" | "chdir"));
    !outside
        && !moves
        && super::command_scope(command).is_some()
        && super::offer::refused(command).is_none()
}

/// Whether every `git` among `words` runs a reading subcommand, with only
/// `--no-pager` or `-P` before it.
fn git_reads_only(words: &[&str]) -> bool {
    let is_git = |w: &str| super::program(w).iter().any(|name| name == "git");
    words.iter().enumerate().all(|(i, word)| {
        if !is_git(word) {
            return true;
        }
        let bare = |w: &str| -> String {
            w.chars()
                .filter(|c| !matches!(c, '"' | '\'' | '\\'))
                .collect::<String>()
                .to_ascii_lowercase()
        };
        let next = words[i + 1..]
            .iter()
            .map(|w| bare(w))
            .find(|w| w != "--no-pager" && w != "-p");
        next.is_some_and(|sub| GIT_READS.contains(&sub.as_str()))
    })
}

/// Whether a fetch names one plain host, by name, that not anyone can
/// receive data at.
fn fetch(url: &str) -> bool {
    super::url_host(url).is_some_and(|host| {
        host.parse::<std::net::IpAddr>().is_err()
            && host.contains('.')
            && !crate::netproxy::is_broad(&host)
    })
}

#[cfg(test)]
mod tests;
