//! Project policies: rules that decide a tool call before the person is
//! asked (`docs/specs/security.md`). A `deny` rule wins; an `auto` rule only
//! counts in a sandboxed session whose network is limited; everything else
//! asks.

use std::path::{Component, Path, PathBuf};

use crate::Core;
use crate::protocol::agents::{SandboxNetwork, SandboxReport, ToolCall, ToolKind};
use crate::protocol::audit::{AuditEvent, DecidedBy};
use crate::protocol::orchestration::PushPlan;
use crate::protocol::permissions::{
    Decision, PermissionAnswer, PermissionId, PermissionRequest, PermissionsEvent,
};
use crate::protocol::policy::{
    Policy, PolicyAction, PolicyEvent, PolicyRequest, PolicyResponse, PolicyRule,
};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError, Response};

/// Rules are written in Claude's syntax (`Bash(git *)`, `Edit(src/**)`,
/// `WebFetch(docs.rs)`): the tools whose rules take a `match`, and what it
/// is tested against, by the call's kind: the command of an `execute`
/// call, the paths of a `read` or `edit` call, the URL of a `fetch` call.
/// The last column says whether "Always allow" offers a rule for the tool.
/// A rule still names the tool: it matches only calls of that name.
const MATCHED_TOOLS: [(&str, ToolKind, bool); 7] = [
    ("Bash", ToolKind::Execute, true),
    ("WebFetch", ToolKind::Fetch, true),
    ("Read", ToolKind::Read, false),
    ("Edit", ToolKind::Edit, true),
    ("MultiEdit", ToolKind::Edit, false),
    ("Write", ToolKind::Edit, true),
    ("NotebookEdit", ToolKind::Edit, false),
];

/// What a rule's `match` is tested against for calls of `tool`; `None`
/// when a rule for it takes no match.
fn matched_kind(tool: &str) -> Option<ToolKind> {
    MATCHED_TOOLS
        .iter()
        .find(|(name, ..)| *name == tool)
        .map(|(_, kind, _)| *kind)
}

/// Shell syntax that runs more than the matched command: such a command
/// never matches an `auto` rule.
const SHELL_JOINS: [&str; 8] = [";", "&", "|", "`", "$(", ">", "<", "\n"];

/// Commands that run whatever their arguments name: a rule for one of
/// them would allow any command, so "Always allow" never offers one.
/// Compared with [`program`]'s names.
const RUNNERS: [&str; 57] = [
    "env",
    "sudo",
    "doas",
    "su",
    "runuser",
    "pkexec",
    "sg",
    "xargs",
    "eval",
    "exec",
    "command",
    "builtin",
    "coproc",
    "trap",
    "source",
    ".",
    "!",
    "nohup",
    "time",
    "timeout",
    "nice",
    "ionice",
    "chrt",
    "taskset",
    "stdbuf",
    "setsid",
    "flock",
    "unshare",
    "nsenter",
    "chroot",
    "fakeroot",
    "systemd-run",
    "script",
    "busybox",
    "strace",
    "parallel",
    "watch",
    "npx",
    "bunx",
    "pnpx",
    "uvx",
    "wsl",
    "start",
    "open",
    "bash",
    "sh",
    "ash",
    "zsh",
    "dash",
    "ksh",
    "mksh",
    "csh",
    "tcsh",
    "fish",
    "pwsh",
    "powershell",
    "cmd",
];

/// Runtimes and tools that take code. Alone, they read it from the
/// terminal or start a prompt, so "Always allow" never offers one
/// without arguments (`git` with no subcommand is in the same place).
const CODE_TAKERS: [&str; 28] = [
    "node",
    "nodejs",
    "python",
    "py",
    "ruby",
    "irb",
    "perl",
    "php",
    "deno",
    "bun",
    "lua",
    "luajit",
    "julia",
    "r",
    "rscript",
    "tclsh",
    "osascript",
    "java",
    "jshell",
    "ghci",
    "groovy",
    "scala",
    "erl",
    "iex",
    "elixir",
    "awk",
    "gawk",
    "git",
];

/// The longest command "Always allow" offers a rule for; longer ones are
/// rarely repeated and hard to read on a card.
const MAX_ALWAYS_COMMAND: usize = 200;

/// Files that say what commands run: an `Edit` rule for one would let the
/// agent change what an allowed command does, so "Always allow" never
/// offers one. Compared by file name, in any case.
const COMMAND_FILES: [&str; 13] = [
    "package.json",
    "makefile",
    "gnumakefile",
    "build.rs",
    "cargo.toml",
    "pyproject.toml",
    "setup.py",
    ".npmrc",
    "justfile",
    ".envrc",
    "lefthook.yml",
    ".pre-commit-config.yaml",
    "rakefile",
];

/// Folders whose files say what commands run, as [`COMMAND_FILES`]: by
/// their path inside the folder, in any case.
const COMMAND_FOLDERS: [&str; 3] = [".github/workflows", ".cargo", ".husky"];

/// The pseudo-tool of rules for an agent's pushes (`push`,
/// `docs/specs/agent-push.md`): `Push(<remote> <branch>)`, where the
/// branch may end in `/*` for every branch below it.
pub(crate) const PUSH_TOOL: &str = "Push";

/// Branches an agent's push always asks about unless a rule names them
/// exactly, compared in any case, with [`PROTECTED_BRANCH_PREFIXES`].
const PROTECTED_BRANCHES: [&str; 12] = [
    "main",
    "master",
    "trunk",
    "develop",
    "development",
    "production",
    "prod",
    "stable",
    "release",
    "staging",
    "next",
    "gh-pages",
];
const PROTECTED_BRANCH_PREFIXES: [&str; 3] = ["release/", "release-", "hotfix/"];

/// Ovra's own branches for agents' work: "Always allow" covers them all.
const AGENT_BRANCHES: &str = "ovra/";

/// How Claude names another MCP server's tools: `mcp__<server>__<tool>`.
pub(crate) const MCP_PREFIX: &str = "mcp__";

/// The server of an MCP tool `mcp__<server>__<tool>`, or `None` for any
/// other name, and for Ovra's own tools, which policies never decide.
pub(crate) fn mcp_server(tool: &str) -> Option<&str> {
    if tool.starts_with(crate::orchestration::IDE_TOOL_PREFIX) {
        return None;
    }
    let (server, name) = tool.strip_prefix(MCP_PREFIX)?.split_once("__")?;
    (!server.is_empty() && !name.is_empty()).then_some(server)
}

/// Whether a rule for `rule_tool` covers a call of `tool`: the same name,
/// or a rule for a whole MCP server (`mcp__xcode`, Claude's syntax) and one
/// of that server's tools.
fn covers(rule_tool: &str, tool: &str) -> bool {
    rule_tool == tool
        || rule_tool
            .strip_prefix(MCP_PREFIX)
            .is_some_and(|server| !server.is_empty() && !server.contains("__"))
            && mcp_server(tool).is_some_and(|s| format!("{MCP_PREFIX}{s}") == rule_tool)
}

/// Held while a `policy.set` compares and stores. One lock for every
/// project and core: changes are rare and quick.
static SETTING: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(crate) fn handle(core: &Core, request: PolicyRequest) -> Result<Response, ProtocolError> {
    let store = core.project_store();
    match request {
        PolicyRequest::Get { project } => Ok(Response::Policy(PolicyResponse::Policy(
            access::shown(store.policy(&project)?, access::Here::of(core)),
        ))),
        PolicyRequest::Set {
            project,
            policy,
            expected,
        } => {
            for rule in &policy.rules {
                check(rule)?;
            }
            if let Some(level) = policy.new_tasks {
                access::check(Some(core), level)?;
            }
            // Comparing and storing under one lock: two changes built from
            // the same policy cannot both be kept.
            let _setting = SETTING
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let stored = access::plain(store.policy(&project)?);
            if let Some(expected) = expected
                && undated(stored.clone()) != undated(access::plain(expected))
            {
                return Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    "The policy changed since this change was made; nothing was kept.",
                ));
            }
            // Without a level from here on: the switches say it.
            let kept = access::still_suggested(
                access::kept(policy, &stored, access::Here::of(core))?,
                &stored,
            );
            let policy = dated(kept, &stored);
            store.set_policy(&project, &policy)?;
            let event = AuditEvent::PolicyChanged {
                policy: policy.clone(),
            };
            crate::audit::record(core, &project, None, event);
            // Only a stricter level reaches running tasks: a task the person
            // set looser keeps it through other changes.
            let (now, was) = (access::level(&policy), access::level(&stored));
            if now < was {
                crate::agents::access::clamp(&core.agents_ctx(), core, &project, now);
            }
            core.emit(PolicyEvent::Changed { project });
            Ok(Response::Policy(PolicyResponse::Policy(access::shown(
                policy,
                access::Here::of(core),
            ))))
        }
    }
}

/// `policy` without the rules' dates and the suggestion mark, which
/// clients may drop: compared so.
fn undated(mut policy: Policy) -> Policy {
    for rule in &mut policy.rules {
        rule.added_ms = None;
    }
    policy.suggested = false;
    policy
}

/// `policy`'s rules dated by the core: one that `stored` has keeps its
/// date (or none, from before dates were kept); a new one is dated now.
/// A client's own date is never kept.
fn dated(mut policy: Policy, stored: &Policy) -> Policy {
    let mut old: Vec<&PolicyRule> = stored.rules.iter().collect();
    let now = crate::agents::now_ms();
    for rule in &mut policy.rules {
        rule.added_ms = None;
        let same = old.iter().position(|r| {
            PolicyRule {
                added_ms: None,
                ..(*r).clone()
            } == *rule
        });
        rule.added_ms = match same {
            Some(i) => old.remove(i).added_ms,
            None => Some(now),
        };
    }
    policy
}

pub(crate) fn check(rule: &PolicyRule) -> Result<(), ProtocolError> {
    let bad = |why: &str| {
        Err(ProtocolError::new(
            ErrorCode::BadRequest,
            format!("{}: {why}", text(rule)),
        ))
    };
    if rule.tool.trim().is_empty() || rule.tool.trim() != rule.tool {
        return bad("the tool name is empty or has spaces around it");
    }
    // `mcp__ovra` would name every one of Ovra's tools.
    if rule.tool.starts_with(crate::orchestration::IDE_TOOL_PREFIX)
        || rule.tool == crate::orchestration::IDE_TOOL_PREFIX.trim_end_matches('_')
    {
        return bad("Ovra's own tools follow their role's rules, not policies");
    }
    if rule.tool == keys::KEY_TOOL {
        return match keys::refused(rule) {
            Some(why) => bad(why),
            None => Ok(()),
        };
    }
    if rule.tool == start::START_TASK_TOOL {
        return match start::refused(rule) {
            Some(why) => bad(why),
            None => Ok(()),
        };
    }
    if rule.tool == folders::READ_FOLDER || rule.tool == folders::WRITE_FOLDER {
        return match folders::refused(rule) {
            Some(why) => bad(why),
            None => Ok(()),
        };
    }
    if rule.tool == crate::tunnels::PUBLIC_LINK && (rule.pattern.is_some() || rule.exact) {
        return bad("a PublicLink rule has no match: it covers every server of the project");
    }
    if rule.tool == crate::db::DB_CHANGES {
        return match &rule.pattern {
            Some(pattern) if !rule.exact && !pattern.trim().is_empty() => Ok(()),
            _ => bad(
                "a DatabaseChanges match is one database as Ovra shows it, such as postgres://app@db.example.com:5432/app",
            ),
        };
    }
    if rule.tool == crate::agents::AGENTS_IN_FOLDER && (rule.pattern.is_some() || rule.exact) {
        return bad("an AgentsInFolder rule has no match: it covers every agent of the project");
    }
    if rule.tool == crate::desktop::DESKTOP_APPS && (rule.pattern.is_some() || rule.exact) {
        return bad("a DesktopApps rule has no match: it covers every app agents launch");
    }
    if rule.tool == PUSH_TOOL {
        return match &rule.pattern {
            Some(pattern) if rule.exact || push_pattern(pattern).is_none() => bad(
                "a Push match is a remote and a branch, such as origin ovra/* or origin fix-login",
            ),
            _ => Ok(()),
        };
    }
    let kind = matched_kind(&rule.tool);
    if rule.exact && (kind != Some(ToolKind::Execute) || rule.pattern.is_none()) {
        return bad("only a Bash rule with a match can match the exact command");
    }
    // An exact deny or ask would let `npm test -- -u` through a rule
    // meant to stop `npm test`.
    if rule.exact && rule.action != PolicyAction::Auto {
        return bad(
            "only an auto rule can match the exact command; a deny or ask matches the prefix",
        );
    }
    let Some(pattern) = &rule.pattern else {
        return Ok(());
    };
    if pattern.trim().is_empty() {
        return bad("the match is empty; leave it out to match every call");
    }
    match kind {
        Some(ToolKind::Execute) => return Ok(()),
        Some(ToolKind::Fetch) => {
            return match crate::netproxy::parse_host(pattern) {
                Ok(host) if host == *pattern => Ok(()),
                _ => bad("a WebFetch match is one host in lower case, such as docs.rs"),
            };
        }
        Some(ToolKind::Read | ToolKind::Edit) => {}
        _ => {
            return bad(
                "only Bash, WebFetch and file tools take a match; leave it out to match every call",
            );
        }
    }
    let segments: Vec<&str> = pattern.split(['/', '\\']).collect();
    if pattern.starts_with('/')
        || pattern.starts_with('\\')
        || pattern.contains(':')
        || segments
            .iter()
            .any(|s| *s == ".." || *s == "." || s.is_empty())
    {
        return bad(
            "a path glob is relative to the session's folder, stays inside it and has no empty or `.` parts",
        );
    }
    Ok(())
}

/// The rule "Always allow" offers for a call no project rule decided: the
/// narrowest `auto` rule that matches it, or `None`. Only where `auto`
/// rules count ([`counts_auto`]), and
/// never for a path outside `work_dir`, a protected path, a command that
/// runs other commands, or a host where anyone can receive data.
pub(crate) fn always_rule(
    policy: &Policy,
    tool: &str,
    call: &ToolCall,
    work_dir: &Path,
    sandbox: Option<&SandboxReport>,
) -> Option<PolicyRule> {
    if !counts_auto(policy, sandbox) {
        return None;
    }
    // A read or search outside the folder: reading the folder it names.
    if let Some(rule) = folders::offered(call, work_dir) {
        return Some(rule);
    }
    // Another MCP server's tool: the tool itself, whatever its input
    // (Claude's rules take no match for one either).
    if mcp_server(tool).is_some() {
        return Some(PolicyRule {
            tool: tool.to_owned(),
            pattern: None,
            action: PolicyAction::Auto,
            exact: false,
            from_approval: true,
            added_ms: None,
        });
    }
    let (_, kind, _) = MATCHED_TOOLS
        .iter()
        .find(|(name, _, always)| *name == tool && *always)?;
    let pattern = match kind {
        ToolKind::Execute => command_scope(call.command.as_deref()?)?,
        // The exact file: a glob could cover a protected path.
        ToolKind::Edit => {
            let [path] = call.paths.as_slice() else {
                return None;
            };
            // Checked as the file system compares names; offered as written.
            let folded = inside(work_dir, Path::new(path))?;
            let special = folded.contains(['*', '?', '[', ':']);
            let kept = special
                || short_name(&folded)
                || crate::protected::changes(&folded, None)
                || runs_commands(&folded);
            (!kept).then(|| as_written(work_dir, Path::new(path)))??
        }
        ToolKind::Fetch => {
            let host = url_host(call.url.as_deref()?)?;
            let named = host.parse::<std::net::IpAddr>().is_err() && host.contains('.');
            (named && !crate::netproxy::is_broad(&host)).then_some(host)?
        }
        _ => return None,
    };
    let rule = PolicyRule {
        tool: tool.to_owned(),
        pattern: Some(pattern),
        action: PolicyAction::Auto,
        // The command offered, not every command it starts.
        exact: *kind == ToolKind::Execute,
        from_approval: true,
        added_ms: None,
    };
    let fits = check(&rule).is_ok() && matches(&rule, call, work_dir, PolicyAction::Auto);
    fits.then_some(rule)
}

/// The command itself, in single spaces, when a rule for it stays narrow:
/// no runner, variable or path outside the folder, no protected path, no
/// word the shell expands.
fn command_scope(command: &str) -> Option<String> {
    let words: Vec<&str> = command.split_whitespace().collect();
    let first = words.first()?;
    // Each part of `--file=x` too.
    let outside = |w: &&str| {
        w.split('=').any(|part| {
            let bare = part.trim_matches(['"', '\'']);
            let bare = bare.strip_prefix("./").unwrap_or(bare);
            bare.starts_with(['/', '\\', '~', '$', '%'])
                || bare.contains("..")
                || bare.as_bytes().get(1) == Some(&b':')
                || crate::protected::changes(bare, None)
                // Keys and passwords always ask (ADR 0019).
                || crate::context::names_secret(bare)
        })
    };
    // Globs, braces and variables expand past that check, into names it
    // never saw; a quote or backslash inside a word can hide what it
    // starts (`.cl\aude` is `.claude`).
    let expands = |w: &&str| {
        w.contains(['*', '?', '[', '{', '$', '\\'])
            || w.char_indices()
                .any(|(i, c)| matches!(c, '"' | '\'') && i != 0 && i + 1 != w.len())
    };
    let program = program(first);
    let runs = |list: &[&str]| program.iter().any(|name| list.contains(&name.as_str()));
    if SHELL_JOINS.iter().any(|j| command.contains(j))
        || runs(&RUNNERS)
        || (words.len() == 1 && runs(&CODE_TAKERS))
        || first.contains('=')
        || words.iter().any(outside)
        || words.iter().any(expands)
    {
        return None;
    }
    let scope = words.join(" ");
    (scope.len() <= MAX_ALWAYS_COMMAND).then_some(scope)
}

/// Whether `path` (relative, `/` separators) is in git's own folder or a
/// file that says what commands run. Windows drops trailing dots and
/// spaces from names and knows `.git` as `git~1` too.
fn runs_commands(path: &str) -> bool {
    let parts: Vec<String> = path
        .split('/')
        .map(|p| p.trim_end_matches(['.', ' ']).to_ascii_lowercase())
        .collect();
    let in_git = parts.iter().any(|p| p == ".git" || p.starts_with("git~"));
    let named = parts
        .last()
        .is_some_and(|name| COMMAND_FILES.contains(&name.as_str()));
    let folder = COMMAND_FOLDERS.iter().any(|folder| {
        let folder: Vec<&str> = folder.split('/').collect();
        parts.len() > folder.len() && parts.iter().zip(&folder).all(|(p, f)| p == f)
    });
    in_git || named || folder
}

/// Whether a part of `path` may be a Windows 8.3 short name, such as
/// `PACKAG~1.JSO` for `package.json`: `~` and a digit. Such a name may
/// stand for any file, those the checks above keep out too.
fn short_name(path: &str) -> bool {
    path.split(['/', '\\']).any(|part| {
        part.as_bytes()
            .windows(2)
            .any(|w| w[0] == b'~' && w[1].is_ascii_digit())
    })
}

/// Whether `command` makes `*` match hidden names: bash's `dotglob` (or a
/// `GLOBIGNORE`), zsh's `globdots` or a `(D)` glob qualifier (`*(D)`).
fn dotglob(command: &str) -> bool {
    // zsh's `(D)` qualifier after any glob (`*(D)`, `????(.D)`).
    let qualifier = command.match_indices('(').any(|(at, _)| {
        let glob = command[..at].ends_with(['*', '?', ']']);
        let rest = &command[at + 1..];
        glob && rest.find(')').is_some_and(|end| {
            let q = &rest[..end];
            q.contains('D')
                && q.chars().all(|c| {
                    c.is_ascii_alphanumeric() || matches!(c, '.' | '^' | '-' | ':' | '[' | ']')
                })
        })
    });
    // Options as the shell reads them: without quotes or backslashes,
    // and as zsh reads them, without case or `_` (`GLOB_DOTS`).
    let plain: String = command
        .chars()
        .filter(|c| !matches!(c, '\'' | '"' | '\\' | '_' | '$'))
        .collect::<String>()
        .to_ascii_lowercase();
    // Any shell option a command sets may be one of them, spelled in a
    // way not read here (`shopt -s dot${x}glob`); a word `shopt` in other
    // text (`rg shopt scripts/`) sets none.
    let sets_option = ["shopt", "setopt"].iter().any(|o| {
        plain.match_indices(o).any(|(at, _)| {
            let before = plain[..at].trim_end();
            before.is_empty()
                || before.ends_with([';', '&', '|', '(', '\n', '{'])
                || before.ends_with("-c")
                || before.ends_with("eval")
                || before.ends_with("then")
                || before.ends_with("do")
        })
    });
    qualifier
        || sets_option
        || ["dotglob", "globdots", "globignore"]
            .iter()
            .any(|o| plain.contains(o))
}

/// `word` with each glob segment that starts with `*` or `?` led by a
/// dot, as `dotglob` may expand it (`config/*` to `config/.env`); `None`
/// when it has none.
fn dotted_glob(word: &str) -> Option<String> {
    let mut any = false;
    let dotted: Vec<String> = word
        .split('/')
        .map(|seg| {
            if seg.starts_with(['*', '?']) {
                any = true;
                format!(".{seg}")
            } else {
                seg.to_owned()
            }
        })
        .collect();
    any.then(|| dotted.join("/"))
}

/// The names the shell may find for a command's first word: without
/// quotes, backslashes, folder, `.exe` or version (`python3.12`), in lower
/// case. Two when a backslash may be an escape or a Windows folder.
fn program(word: &str) -> Vec<String> {
    let name = |word: &str| {
        let bare: String = word.chars().filter(|c| !matches!(c, '"' | '\'')).collect();
        let bare = bare.rsplit('/').next().unwrap_or_default().to_lowercase();
        let bare = bare.strip_suffix(".exe").unwrap_or(&bare);
        // `.` is a runner of its own; a name is never only a version.
        match bare.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.') {
            "" => bare.to_owned(),
            stem => stem.to_owned(),
        }
    };
    let escaped = name(&word.replace('\\', ""));
    let folder = name(word.rsplit('\\').next().unwrap_or_default());
    if escaped == folder {
        vec![escaped]
    } else {
        vec![escaped, folder]
    }
}

/// "Always allow" on the pending request `id`, as `by`: takes the request, so no
/// other answer can come between, adds the rule it offers to its project's
/// policy, then answers it. Refuses, adding nothing, when the request is
/// no longer pending, offers no rule, or a project rule now asks about or
/// refuses the call. With `saved_answers` it turns the project's saved
/// answers on in the same change, which a request that needs them must ask
/// for and one that does not cannot.
pub(crate) fn answer_always(
    core: &Core,
    id: &PermissionId,
    answer: PermissionAnswer,
    prefix: bool,
    saved_answers: bool,
    by: DecidedBy,
) -> Result<(), ProtocolError> {
    let bad = |why: &str| Err(ProtocolError::new(ErrorCode::BadRequest, why));
    if answer.decision != Decision::Allow {
        return bad("only an allow can add a rule");
    }
    let gone = || {
        Err(ProtocolError::new(
            ErrorCode::NotFound,
            format!(
                "permission request {} is not pending; no rule was added",
                id.0
            ),
        ))
    };
    let permissions = &core.sessions().permissions;
    // Held until the rule is stored: no policy change comes between the
    // check below and the store.
    let setting = SETTING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some(taken) = permissions.take(id) else {
        return gone();
    };
    // Checked again on the request taken: a key's or the computer's own
    // card is never a phone's to always allow (ADR 0014).
    if matches!(by, DecidedBy::Phone { .. })
        && (taken.request.tool == keys::KEY_TOOL || crate::companion::desktop_only(&taken.request))
    {
        drop(setting);
        core.sessions().put_back(taken, &core.sink());
        return Err(ProtocolError::new(
            ErrorCode::Forbidden,
            "this is answered on the computer only",
        ));
    }
    let request = &taken.request;
    let offered = if prefix {
        &request.always_prefix
    } else {
        &request.always
    };
    let refused = match (offered, &request.cwd) {
        _ if saved_answers != request.always_needs_saved_answers => Some(ProtocolError::new(
            ErrorCode::BadRequest,
            if saved_answers {
                "this request needs no saved answers; nothing was changed"
            } else {
                "this rule counts only with saved answers on; nothing was added"
            },
        )),
        (Some(rule), Some(cwd)) => added(core, request, rule, Path::new(cwd), &by).err(),
        _ => Some(ProtocolError::new(
            ErrorCode::BadRequest,
            "this request offers no rule to always allow",
        )),
    };
    drop(setting);
    if let Some(refused) = refused {
        // Still pending, for an Allow once or a Deny.
        core.sessions().put_back(taken, &core.sink());
        return Err(refused);
    }
    let decision = answer.decision;
    taken.answer(answer, by);
    core.emit(PermissionsEvent::Resolved {
        id: id.clone(),
        decision,
    });
    Ok(())
}

/// Drops the `UseKey` rules of key `name`, which the person removed or
/// pointed elsewhere: an "Always allow" given for one binding never carries
/// over to another (`docs/specs/secrets-consent.md`).
pub(crate) fn forget_key(
    core: &Core,
    project: &ProjectId,
    name: &str,
) -> Result<(), ProtocolError> {
    let store = core.project_store();
    let _setting = SETTING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut policy = store.policy(project)?;
    let before = policy.rules.len();
    policy
        .rules
        .retain(|r| !(r.tool == keys::KEY_TOOL && r.pattern.as_deref() == Some(name)));
    if policy.rules.len() == before {
        return Ok(());
    }
    store.set_policy(project, &policy)?;
    let event = AuditEvent::PolicyChanged { policy };
    crate::audit::record(core, project, None, event);
    core.emit(PolicyEvent::Changed {
        project: project.clone(),
    });
    Ok(())
}

/// Adds `rule`, offered by `request`, to its project's policy, unless a
/// project rule now asks about or refuses the call. The caller holds
/// [`SETTING`].
fn added(
    core: &Core,
    request: &PermissionRequest,
    rule: &PolicyRule,
    cwd: &Path,
    by: &DecidedBy,
) -> Result<(), ProtocolError> {
    let store = core.project_store();
    let mut policy = store.policy(&request.project)?;
    let turn_on = request.always_needs_saved_answers && !policy.saved_answers();
    if turn_on {
        policy.saved_answers = Some(true);
    }
    // Without a sandbox only deny and ask rules decide, but for pushes,
    // whose rules count either way.
    let decided = match request.tool.as_str() {
        PUSH_TOOL => {
            let plan: PushPlan = serde_json::from_value(request.input.clone()).map_err(|_| {
                ProtocolError::new(ErrorCode::BadRequest, "this push request is unreadable")
            })?;
            // An auto rule that now matches allows the push as it would.
            decide_push(&policy, &push_target(&plan))
                .filter(|(action, _)| *action != PolicyAction::Auto)
        }
        keys::KEY_TOOL => {
            let name = request.input["key"].as_str().ok_or_else(|| {
                ProtocolError::new(ErrorCode::BadRequest, "this key request is unreadable")
            })?;
            keys::decide(&policy, name, None)
        }
        start::START_TASK_TOOL => {
            let root = request.input["root"].as_str().ok_or_else(|| {
                ProtocolError::new(ErrorCode::BadRequest, "this task request is unreadable")
            })?;
            start::decide(&policy, root)
        }
        // An auto rule that now matches (the person may have turned on
        // "Also without a sandbox") allows the call as the new one would.
        tool => decide(&policy, tool, &request.call, cwd, None)
            .filter(|(action, _)| *action != PolicyAction::Auto),
    };
    if decided.is_some() {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "a project rule now asks about this call; nothing was added",
        ));
    }
    // The same rule, wherever it came from, is there already.
    let same = |r: &PolicyRule| {
        r.tool == rule.tool
            && r.pattern == rule.pattern
            && r.action == rule.action
            && r.exact == rule.exact
    };
    if policy.rules.iter().any(same) && !turn_on {
        return Ok(());
    }
    let rule = PolicyRule {
        added_ms: Some(crate::agents::now_ms()),
        ..rule.clone()
    };
    let new_rule = !policy.rules.iter().any(same);
    if new_rule {
        policy.rules.push(rule.clone());
    }
    // The suggestion ends with the person's own choice of saved answers.
    policy.suggested = policy.suggested && !turn_on;
    store.set_policy(&request.project, &policy)?;
    if turn_on {
        let event = AuditEvent::PolicyChanged {
            policy: policy.clone(),
        };
        crate::audit::record(core, &request.project, Some(&request.session), event);
    }
    if new_rule {
        let event = AuditEvent::RuleAdded {
            rule,
            by: by.clone(),
        };
        crate::audit::record(core, &request.project, Some(&request.session), event);
    }
    core.emit(PolicyEvent::Changed {
        project: request.project.clone(),
    });
    Ok(())
}

/// Adds `rule` to `project`'s policy as the person's own "Always allow"
/// from a look back (`docs/specs/week-overview.md`): only while "Always
/// allow" would still offer exactly `rule` for `call` of `tool` in
/// `work_dir` run as `sandbox`, no project rule decides the call, and the
/// rule counts without turning saved answers on. Refused otherwise, adding
/// nothing.
pub(crate) fn allow_offered(
    core: &Core,
    project: &ProjectId,
    tool: &str,
    call: &ToolCall,
    work_dir: &Path,
    sandbox: Option<&SandboxReport>,
    rule: &PolicyRule,
) -> Result<(), ProtocolError> {
    let store = core.project_store();
    let _setting = SETTING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut policy = store.policy(project)?;
    let offered = offer::offer(&policy, tool, call, work_dir, sandbox);
    let still = !offered.needs_saved_answers
        && offered.exact.as_ref() == Some(rule)
        && decide(&policy, tool, call, work_dir, sandbox).is_none();
    if !still {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "this command is no longer offered to always allow; nothing was added",
        ));
    }
    let rule = PolicyRule {
        added_ms: Some(crate::agents::now_ms()),
        ..rule.clone()
    };
    policy.rules.push(rule.clone());
    store.set_policy(project, &policy)?;
    let event = AuditEvent::RuleAdded {
        rule,
        by: DecidedBy::Person,
    };
    crate::audit::record(core, project, None, event);
    core.emit(PolicyEvent::Changed {
        project: project.clone(),
    });
    Ok(())
}

/// A rule as people read it: `Bash(npm test)`, or `WebFetch` for every call.
pub(crate) fn text(rule: &PolicyRule) -> String {
    match &rule.pattern {
        Some(pattern) => format!("{}({pattern})", rule.tool),
        None => rule.tool.clone(),
    }
}

/// What `policy` says about one call of `tool` in a session working in
/// `work_dir` and run as `sandbox` reports: the action and the rule that
/// decided it, or `None` when the person is asked as usual.
pub(crate) fn decide(
    policy: &Policy,
    tool: &str,
    call: &ToolCall,
    work_dir: &Path,
    sandbox: Option<&SandboxReport>,
) -> Option<(PolicyAction, String)> {
    // Push, UseKey and StartTask rules decide Ovra's own pushes, keys and
    // tasks elsewhere, never an agent's tool that happens to have the name.
    if tool == PUSH_TOOL || tool == keys::KEY_TOOL || tool == start::START_TASK_TOOL {
        return None;
    }
    let matching = |action: PolicyAction| {
        policy
            .rules
            .iter()
            .filter(|r| r.action == action && covers(&r.tool, tool))
            .find(|r| matches(r, call, work_dir, action))
            .map(|r| (action, text(r)))
    };
    if let Some(denied) = matching(PolicyAction::Deny) {
        return Some(denied);
    }
    // Skipping the question is safe only where the sandbox contains a
    // mistake, and only if the runtime said it ran one; elsewhere only
    // when the person chose so for the project.
    let counts = counts_auto(policy, sandbox);
    let folder = folders::decide(policy, call, work_dir, counts);
    if let Some(denied) = folder.clone().filter(|(a, _)| *a == PolicyAction::Deny) {
        return Some(denied);
    }
    // An ask rule wins over an auto rule: the stricter one decides.
    if let Some(asked) = matching(PolicyAction::Ask) {
        return Some(asked);
    }
    if counts {
        return matching(PolicyAction::Auto).or(folder);
    }
    None
}

/// Whether `auto` rules and "Always allow" count for a session run as
/// `sandbox` says: in a sandbox whose network is limited, or anywhere once
/// the person turned on saved answers without a sandbox
/// ([`Policy::saved_answers`], ADR 0019; `docs/specs/unsandboxed-rules.md`).
pub(crate) fn counts_auto(policy: &Policy, sandbox: Option<&SandboxReport>) -> bool {
    policy.saved_answers() || sandbox.is_some_and(|s| s.network != SandboxNetwork::Open)
}

/// [`decide`] for a hook that decides alone, outside the core
/// (`docs/specs/claude-terminal-fallback.md`): deny and ask rules only.
/// An auto rule never skips a question there: the agent asks in its own
/// prompt, where Ovra cannot apply it.
pub fn decide_in_hook(
    policy: &Policy,
    tool: &str,
    call: &ToolCall,
    work_dir: &Path,
) -> Option<(PolicyAction, String)> {
    decide(policy, tool, call, work_dir, None).filter(|(action, _)| *action != PolicyAction::Auto)
}

/// [`decide`] for a worker across repositories
/// (`docs/specs/multi-repo.md`): `main` is its project's policy and folder,
/// `linked` each linked repository's policy and copy. Relative paths are
/// the agent's, so they are made absolute against the main folder first.
/// A deny or ask of any of them holds; an auto rule of a linked one allows
/// only a file tool that names paths, every one inside that copy, so
/// commands, fetches and paths elsewhere are allowed by the main rules
/// alone.
pub(crate) fn decide_across(
    main: (&Policy, &Path),
    linked: &[(Policy, std::path::PathBuf)],
    tool: &str,
    call: &ToolCall,
    sandbox: Option<&SandboxReport>,
) -> Option<(PolicyAction, String)> {
    if tool == PUSH_TOOL || tool == keys::KEY_TOOL || tool == start::START_TASK_TOOL {
        return None;
    }
    let absolute = ToolCall {
        paths: call
            .paths
            .iter()
            .map(|p| main.1.join(p).to_string_lossy().into_owned())
            .collect(),
        ..call.clone()
    };
    let call = &absolute;
    let parts = || std::iter::once(main).chain(linked.iter().map(|(p, d)| (p, d.as_path())));
    let matching = |policy: &Policy, dir: &Path, action: PolicyAction| {
        policy
            .rules
            .iter()
            .filter(|r| r.action == action && covers(&r.tool, tool))
            .find(|r| matches(r, call, dir, action))
            .map(|r| (action, text(r)))
    };
    if let Some(found) = parts().find_map(|(p, d)| matching(p, d, PolicyAction::Deny)) {
        return Some(found);
    }
    // The main project's folders outside it: a deny holds as in `decide`.
    let counts = counts_auto(main.0, sandbox);
    let folder = folders::decide(main.0, call, main.1, counts);
    if let Some(denied) = folder.clone().filter(|(a, _)| *a == PolicyAction::Deny) {
        return Some(denied);
    }
    if let Some(found) = parts().find_map(|(p, d)| matching(p, d, PolicyAction::Ask)) {
        return Some(found);
    }
    if !counts {
        return None;
    }
    if let Some(found) = matching(main.0, main.1, PolicyAction::Auto).or(folder) {
        return Some(found);
    }
    let file_tool = matches!(call.kind, ToolKind::Read | ToolKind::Edit)
        && matches!(matched_kind(tool), Some(ToolKind::Read | ToolKind::Edit))
        && !call.paths.is_empty();
    linked
        .iter()
        .filter(|_| file_tool)
        // Each linked project's own choice counts for its own rules.
        .filter(|(p, _)| counts_auto(p, sandbox))
        .filter(|(_, d)| call.paths.iter().all(|p| inside(d, Path::new(p)).is_some()))
        .find_map(|(p, d)| matching(p, d, PolicyAction::Auto))
}

/// Whether `rule`, which names the call's tool, matches `call`: its
/// `match` is tested against the field the rule's tool takes it for
/// ([`MATCHED_TOOLS`]).
fn matches(rule: &PolicyRule, call: &ToolCall, work_dir: &Path, action: PolicyAction) -> bool {
    let kind = matched_kind(&rule.tool);
    // An `auto` rule allows only the kind of call it was written for, even
    // when a runtime maps the tool it names to another kind; a deny or ask
    // holds whatever the call is mapped to.
    if action == PolicyAction::Auto && kind.is_some() && kind != Some(call.kind) {
        return false;
    }
    let Some(pattern) = &rule.pattern else {
        return true;
    };
    if kind == Some(ToolKind::Execute) {
        let Some(command) = call.command.as_deref() else {
            return false;
        };
        let fits = |part: &str| {
            // `check` refuses an exact deny or ask; one stored anyway
            // still matches the prefix.
            if rule.exact && action == PolicyAction::Auto {
                words(part) == words(pattern)
            } else {
                starts_with_words(part, pattern)
            }
        };
        return if action == PolicyAction::Auto {
            // A prefix allows only commands as narrow as "Always allow"
            // would offer: nothing outside the folder, no protected path,
            // runner or expansion past what the prefix names.
            // nor a kind "Always allow" never offers (`Bash(npm run)`
            // does not cover `npm run x; npm install`, nor `Bash(cargo)`
            // a written `cargo install`).
            let narrow = rule.exact
                || (command_scope(command).is_some() && offer::refused(command).is_none());
            !SHELL_JOINS.iter().any(|j| command.contains(j)) && narrow && fits(command)
        } else {
            // A deny looks at every part of a joined command.
            command.split(['\n', ';', '&', '|']).any(fits)
        };
    }
    if kind == Some(ToolKind::Fetch) {
        return match call.url.as_deref().and_then(url_host) {
            // `auto` allows the host it names and nothing else.
            Some(host) if action == PolicyAction::Auto => host == *pattern,
            // A deny or ask covers the host's subdomains too.
            Some(host) => host == *pattern || host.ends_with(&format!(".{pattern}")),
            // A URL whose host Ovra cannot read may be the host a deny or
            // ask names, written another way: the rule holds.
            None => action != PolicyAction::Auto,
        };
    }
    if !matches!(kind, Some(ToolKind::Read | ToolKind::Edit)) || call.paths.is_empty() {
        return false;
    }
    let fits = |path: &String| match inside(work_dir, Path::new(path)) {
        Some(rel) => glob(pattern, &rel),
        None => false,
    };
    // `auto` allows a call only when it allows every file the call names;
    // a deny or ask holds when it covers any of them.
    if action == PolicyAction::Auto {
        call.paths.iter().all(fits)
    } else {
        call.paths.iter().any(fits)
    }
}

/// The host an `http` or `https` URL names, as the netproxy writes hosts;
/// `None` for anything else: a URL with user info, which readers may take
/// for the host, or a host with escapes, non-ASCII letters or dots other
/// than `.`, which a URL parser may turn into another host.
fn url_host(url: &str) -> Option<String> {
    let (scheme, rest) = url.trim().split_once("://")?;
    if !["http", "https"]
        .iter()
        .any(|s| scheme.eq_ignore_ascii_case(s))
    {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains(['@', '\\']) {
        return None;
    }
    let host = match authority.rsplit_once(':') {
        Some((host, port)) if !port.contains(']') => {
            port.bytes().all(|b| b.is_ascii_digit()).then_some(host)?
        }
        _ => authority,
    };
    crate::netproxy::parse_host(host).ok()
}

/// Whether `command` starts with the words of `prefix`, on a word boundary.
fn starts_with_words(command: &str, prefix: &str) -> bool {
    let (command, prefix) = (words(command), words(prefix));
    !prefix.is_empty() && command.starts_with(&prefix)
}

fn words(text: &str) -> Vec<&str> {
    text.split_whitespace().collect()
}

/// `path` relative to `work_dir`, with `/` separators, if it stays inside;
/// in lower case where file names are case-insensitive ([`fold`]).
/// Lexical: the sandbox, not this, contains symbolic links.
pub(crate) fn inside(work_dir: &Path, path: &Path) -> Option<String> {
    as_written(work_dir, path).map(|rel| fold(&rel))
}

/// [`inside`], with the names as the path spells them: for rules shown to
/// the person.
pub(crate) fn as_written(work_dir: &Path, path: &Path) -> Option<String> {
    let full = if path.is_absolute() {
        path.to_path_buf()
    } else {
        work_dir.join(path)
    };
    let mut clean = PathBuf::new();
    for part in full.components() {
        match part {
            Component::ParentDir => {
                if !clean.pop() {
                    return None;
                }
            }
            Component::CurDir => {}
            other => clean.push(other),
        }
    }
    // File names are case-insensitive on macOS and Windows: `/W/A` there is
    // inside `/w`.
    let name = |c: Component<'_>| fold(&c.as_os_str().to_string_lossy());
    let mut parts = clean.components();
    for base in work_dir.components() {
        if parts.next().map(name) != Some(name(base)) {
            return None;
        }
    }
    let parts: Vec<String> = parts
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// `*` within a segment, `?` one character, `**` any number of segments.
/// Case-insensitive where file names are (macOS, Windows).
fn glob(pattern: &str, path: &str) -> bool {
    let (pattern, path) = (fold(pattern).replace('\\', "/"), fold(path));
    let pattern: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty()).collect();
    let path: Vec<&str> = path.split('/').collect();
    segments(&pattern, &path)
}

/// A file name as the file system compares it.
pub(crate) fn fold(name: &str) -> String {
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        name.to_lowercase()
    } else {
        name.to_owned()
    }
}

fn segments(pattern: &[&str], path: &[&str]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((&"**", rest)) => (0..=path.len()).any(|skip| segments(rest, &path[skip..])),
        Some((first, rest)) => match path.split_first() {
            Some((name, more)) => segment(first, name) && segments(rest, more),
            None => false,
        },
    }
}

/// Whether the shell may expand the glob segment `glob` to `name`: `*`
/// and `?` match no leading dot unless the glob starts with one, `[` and
/// `{` are taken to match anything.
pub(crate) fn may_match(glob: &str, name: &str) -> bool {
    glob.contains(['[', '{'])
        || ((glob.starts_with('.') || !name.starts_with('.')) && segment(glob, name))
}

pub(crate) fn segment(pattern: &str, name: &str) -> bool {
    let (p, n): (Vec<char>, Vec<char>) = (pattern.chars().collect(), name.chars().collect());
    fn go(p: &[char], n: &[char]) -> bool {
        match p.split_first() {
            None => n.is_empty(),
            Some(('*', rest)) => (0..=n.len()).any(|skip| go(rest, &n[skip..])),
            Some(('?', rest)) => !n.is_empty() && go(rest, &n[1..]),
            Some((c, rest)) => n.first() == Some(c) && go(rest, &n[1..]),
        }
    }
    go(&p, &n)
}

pub(crate) mod access;
pub(crate) mod folders;
pub(crate) mod full;
pub(crate) mod keys;
pub(crate) mod offer;
pub(crate) mod quiet;
pub(crate) mod reads;
pub(crate) mod start;
#[cfg(test)]
mod tests;

/// A push as rules see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PushTarget<'a> {
    pub(crate) remote: &'a str,
    pub(crate) branch: &'a str,
    /// One of [`protected_branch`]'s, or not the worker's own branch:
    /// only a rule naming it exactly pushes to it without asking, and
    /// "Always allow" offers none.
    pub(crate) protected: bool,
}

/// The push a plan makes, as the push rules see it.
pub(crate) fn push_target(plan: &PushPlan) -> PushTarget<'_> {
    PushTarget {
        remote: &plan.remote,
        branch: &plan.branch,
        protected: plan.protected_branch || !plan.own_branch,
    }
}

/// Whether an agent's push to `branch` always asks unless a rule names
/// it exactly: a usual name for a shared branch, or `tracked`, the branch
/// the main checkout's branch tracks on that remote.
pub(crate) fn protected_branch(branch: &str, tracked: Option<&str>) -> bool {
    let lower = branch.to_ascii_lowercase();
    PROTECTED_BRANCHES.contains(&lower.as_str())
        || PROTECTED_BRANCH_PREFIXES
            .iter()
            .any(|p| lower.starts_with(p))
        || tracked.is_some_and(|t| t.eq_ignore_ascii_case(branch))
}

/// Branches whose name marks a deploy or publication target: a push there
/// asks at Auto too, as Claude Code's auto mode leaves it to its
/// classifier; compared in any case.
const DEPLOY_BRANCHES: [&str; 7] = [
    "production",
    "prod",
    "stable",
    "release",
    "staging",
    "live",
    "gh-pages",
];

/// Whether `branch` is named as a deploy or publication target.
pub(crate) fn deploy_branch(branch: &str) -> bool {
    let lower = branch.to_ascii_lowercase();
    DEPLOY_BRANCHES.iter().any(|name| {
        lower
            .strip_prefix(name)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(['-', '/', '_']))
    }) || PROTECTED_BRANCH_PREFIXES
        .iter()
        .any(|p| lower.starts_with(p))
        || lower.starts_with("deploy")
}

/// A Push match's remote and branch, the branch without a trailing `*`
/// when it ends in `/*`; `None` when it is not one.
fn push_pattern(pattern: &str) -> Option<(&str, &str, bool)> {
    let (remote, branch) = pattern.split_once(' ')?;
    crate::pr::remote_name(Some(remote.to_owned())).ok()?;
    match branch.strip_suffix("/*") {
        Some(prefix) => {
            crate::pr::ref_name(prefix).ok()?;
            Some((remote, &branch[..=prefix.len()], true))
        }
        None => {
            crate::pr::ref_name(branch).ok()?;
            Some((remote, branch, false))
        }
    }
}

/// How the activity log names what an accepted agreement let run
/// (`docs/specs/agreements.md`).
pub(crate) const AGREED_RULE: &str = "Agreed in this task";

/// What `policy` says about an agent's push to `target`, as [`decide`]
/// does for tool calls: `deny` wins, then `ask`, then `auto`. Unlike a
/// tool call's, an `auto` push rule counts without a sandbox too: Ovra
/// itself builds and sends the push, never forced and without protected
/// files, so no sandbox stands between it and the remote anyway (ADR
/// 0010). A protected branch is pushed to without asking only by a rule
/// that names it exactly.
pub(crate) fn decide_push(
    policy: &Policy,
    target: &PushTarget<'_>,
) -> Option<(PolicyAction, String)> {
    let matching = |action: PolicyAction| {
        policy
            .rules
            .iter()
            .filter(|r| r.action == action && r.tool == PUSH_TOOL)
            .find(|r| push_matches(r, target, action))
            .map(|r| (action, text(r)))
    };
    matching(PolicyAction::Deny)
        .or_else(|| matching(PolicyAction::Ask))
        .or_else(|| matching(PolicyAction::Auto))
}

fn push_matches(rule: &PolicyRule, target: &PushTarget<'_>, action: PolicyAction) -> bool {
    let wide_ok = action != PolicyAction::Auto || !target.protected;
    let Some(pattern) = &rule.pattern else {
        return wide_ok;
    };
    match push_pattern(pattern) {
        Some((remote, _, _)) if remote != target.remote => false,
        Some((_, prefix, true)) => target.branch.starts_with(prefix) && wide_ok,
        Some((_, branch, false)) => branch == target.branch,
        // A match `check` would refuse, stored anyway: a deny or ask
        // holds, an auto allows nothing.
        None => action != PolicyAction::Auto,
    }
}

/// The rule "Always allow" offers for a push no rule decided, with or
/// without a sandbox. For the worker's own branch, Ovra's agent branches
/// on the remote (`Push(origin ovra/*)`), which lets each worker push to
/// its own. For a shared branch ([`protected_branch`] by name), the
/// switch for that branch alone (`Push(origin main)`): the only way such a
/// push stops asking, turned on by the person's press on the card that
/// names it. Another branch gets none: only the person writes its rule.
pub(crate) fn always_push(target: &PushTarget<'_>) -> Option<PolicyRule> {
    // Only a worker's own branch is `ovra/<task>/<name>`; under `ovra/`,
    // another worker's branch is refused before a card and another one
    // gets no rule, so no switch can reach Ovra's branches as a set.
    let pattern = if !target.protected && target.branch.starts_with(AGENT_BRANCHES) {
        format!("{} {AGENT_BRANCHES}*", target.remote)
    } else if target.protected && protected_branch(target.branch, None) {
        format!("{} {}", target.remote, target.branch)
    } else {
        return None;
    };
    let rule = PolicyRule {
        tool: PUSH_TOOL.to_owned(),
        pattern: Some(pattern),
        action: PolicyAction::Auto,
        exact: false,
        from_approval: true,
        added_ms: None,
    };
    let fits = check(&rule).is_ok() && push_matches(&rule, target, PolicyAction::Auto);
    fits.then_some(rule)
}
