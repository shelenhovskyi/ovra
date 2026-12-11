//! The command line `claude` is started with.

use std::ffi::OsString;
use std::path::Path;

use tokio::process::Command;

/// Variables a running Claude Code session sets for the processes it starts.
/// When Ovra itself runs inside such a session (an IDE terminal, a Claude
/// Code tool call), they would make our `claude` think it is nested in that
/// session or attach to its IDE, so they are removed. Exact names only; the
/// sandbox, or without one [`crate::env::unsandboxed`], then keeps only an
/// allowlist of the rest.
pub(crate) const NESTED_SESSION_VARS: [&str; 9] = [
    // Set to 1 inside a session; the CLI treats its children as nested.
    "CLAUDECODE",
    // How the parent was started (`cli`, `sdk-ts`, ...).
    "CLAUDE_CODE_ENTRYPOINT",
    // The parent's IDE connection.
    "CLAUDE_CODE_SSE_PORT",
    "ENABLE_IDE_INTEGRATION",
    // The parent session's identity and process.
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_PID",
    "CLAUDE_AGENT_SDK_VERSION",
];

/// Where `claude` keeps its settings, login and transcripts. Set only for
/// an account the user added with its own folder (ADR 0006).
pub(crate) const CONFIG_DIR_VAR: &str = CLAUDE_LISTS.config_var;

/// A command for `claude` (its version, its sign-in) with the environment a
/// session gets, so a check sees what a session will: the allowlist of
/// [`crate::env`], without [`NESTED_SESSION_VARS`], in the account's folder
/// `config_dir` if given.
pub(crate) fn command(executable: &Path, config_dir: Option<&Path>) -> Command {
    let mut command = Command::new(executable);
    let outer = std::env::vars_os().map(|(name, _)| name);
    for name in crate::env::removed(outer, cfg!(windows)) {
        command.env_remove(name);
    }
    if let Some(path) = ovra_core::child_path::login() {
        command.env("PATH", path);
    }
    for name in NESTED_SESSION_VARS {
        command.env_remove(name);
    }
    if let Some(dir) = config_dir {
        command.env(CONFIG_DIR_VAR, dir);
    }
    command
}

/// Claude's own usage statistics off (`DISABLE_TELEMETRY`, Claude Code's
/// documented setting): they carry nothing of the project, and a sandbox's
/// netproxy refuses their host, which filled the activity log with
/// refusals. Sign-in and the work itself are untouched.
const NO_USAGE_REPORTS: (&str, &str) = ("DISABLE_TELEMETRY", "1");

/// Claude's own updater off in Ovra's sessions (`DISABLE_AUTOUPDATER`,
/// Claude Code's documented setting): a sandbox's netproxy refuses its
/// download host, which filled the activity log with refusals, and a
/// binary changing under running work helps none of it. The person's own
/// `claude` still updates itself when they run it.
const NO_SELF_UPDATE: (&str, &str) = ("DISABLE_AUTOUPDATER", "1");

/// The session's command line before a sandbox wraps it: `args` for
/// `executable` in `cwd`, minus [`NESTED_SESSION_VARS`], with
/// [`NO_PROMPTS_ENV`] so its commands never wait for a terminal and
/// [`NO_USAGE_REPORTS`] and [`NO_SELF_UPDATE`], in the account's folder `config_dir` if given.
pub(crate) fn line(
    executable: &Path,
    args: Vec<OsString>,
    cwd: &Path,
    config_dir: Option<&Path>,
) -> CommandLine {
    let mut env: Vec<(OsString, Option<OsString>)> = NESTED_SESSION_VARS
        .iter()
        .map(|name| (OsString::from(name), None))
        .chain(
            NO_PROMPTS_ENV
                .iter()
                .chain([&NO_USAGE_REPORTS, &NO_SELF_UPDATE])
                .map(|(name, value)| (OsString::from(name), Some(OsString::from(value)))),
        )
        .collect();
    if let Some(dir) = config_dir {
        env.push((CONFIG_DIR_VAR.into(), Some(dir.as_os_str().to_owned())));
    }
    CommandLine {
        program: executable.to_path_buf(),
        args,
        env,
        cwd: cwd.to_path_buf(),
    }
}

/// What the session's sandbox shows: the core's profile, with `claude`'s
/// own state from [`CLAUDE_LISTS`] in the account's folder if it has one.
pub(crate) fn profile(spec: &AgentSpec) -> SandboxProfile {
    SandboxProfile {
        agent_state: Some(AgentState {
            lists: &CLAUDE_LISTS,
            config_dir: spec.config_dir.clone(),
        }),
        ..spec.sandbox.clone()
    }
}

/// The process a (possibly wrapped) command line starts.
pub(crate) fn spawnable(line: &CommandLine) -> Command {
    let mut command = Command::new(&line.program);
    command.args(&line.args).current_dir(&line.cwd);
    // The login shell's `PATH`, then the line's: a sandbox's own wins.
    for (name, value) in ovra_core::child_path::env(&line.env) {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    command
}

use ovra_core::no_prompts::NO_PROMPTS_ENV;
use ovra_core::protocol::agents::{AgentModel, SessionMode};
use ovra_core::protocol::levels::{AgentContext, COMPACT_EARLY_TOKENS, Level, model_arg};
use ovra_core::services::{AgentSpec, AgentState, CommandLine, Helpers, SandboxProfile, ToolRole};

use crate::claude_lists::CLAUDE_LISTS;

/// Which Claude Code session the process works in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Conversation {
    /// A new session with an id Ovra chose.
    New(String),
    /// Continues an earlier session; `fork` branches it into a new one.
    Resume { id: String, fork: bool },
    /// A new session `id` that copies session `from` up to its message `at`
    /// (`docs/specs/rewind.md`): `--resume-session-at`, the flag the Claude
    /// Agent SDK passes for its `resumeSessionAt`. `from` stays whole.
    Branch {
        from: String,
        at: String,
        id: String,
    },
}

impl Conversation {
    /// Continues `spec.resume` (keeping its id), a branch of it up to
    /// `spec.resume_at`, or starts anew.
    pub(crate) fn for_spec(spec: &AgentSpec) -> Self {
        match (spec.resume.clone(), spec.resume_at.clone()) {
            (Some(from), Some(at)) => Self::Branch {
                from,
                at,
                id: uuid::Uuid::new_v4().to_string(),
            },
            (Some(id), None) => Self::Resume { id, fork: false },
            (None, _) => Self::New(uuid::Uuid::new_v4().to_string()),
        }
    }

    /// The Claude session id: for a resume without a fork the one
    /// continued, for a branch its new one.
    pub(crate) fn id(&self) -> &str {
        match self {
            Self::New(id) | Self::Resume { id, .. } | Self::Branch { id, .. } => id,
        }
    }
}

/// What a coordinator and a worker are told about their role, after Claude
/// Code's own system prompt.
/// Each ends with how to write what the person reads (`answers.md`), a
/// paragraph of its own.
const COORDINATOR_PROMPT: &str = concat!(
    include_str!("../../../agents/roles/coordinator.md"),
    "\n",
    include_str!("../../../agents/roles/answers.md")
);
const WORKER_PROMPT: &str = concat!(
    include_str!("../../../agents/roles/worker.md"),
    "\n",
    include_str!("../../../agents/roles/answers.md")
);
const RESEARCH_PROMPT: &str = concat!(
    include_str!("../../../agents/roles/research.md"),
    "\n",
    include_str!("../../../agents/roles/answers.md")
);
/// What a plain session (one agent, no IDE tools) is told: end a task with
/// the three-line summary the UI shows before review. One line, so it gets
/// through `cmd.exe` when `claude` is a `.cmd` script.
const TASK_PROMPT: &str = include_str!("../../../agents/roles/task.md").trim_ascii_end();

/// The built-in tools of a research session (ADR 0013): it reads the
/// project and the web, nothing else. The core refuses any other tool too.
pub(crate) const RESEARCH_TOOLS: &str = "Read,Grep,Glob,WebSearch,WebFetch";
/// The same without the web, for prompts that carry other people's text:
/// what they wrote could steer a page read to a URL that carries the
/// project out.
pub(crate) const RESEARCH_TOOLS_OFFLINE: &str = "Read,Grep,Glob";

/// The arguments for one session. Ovra never passes `--bare` (it ignores the
/// subscription login) and never touches credentials; the environment is an
/// allowlist without [`NESTED_SESSION_VARS`], and `CLAUDE_CONFIG_DIR` is
/// set only to the folder of an account the user added (ADR 0006).
///
/// `ide` passes Ovra's in-process `ovra` MCP server (its IDE tools), whose
/// messages come back as `mcp_message` control requests. A coordinator only
/// reads the project and directs workers: it gets no built-in tool that
/// writes or runs anything (owner decision, 2026-11-24). A `research`
/// session gets [`RESEARCH_TOOLS`] and no IDE tools. `level` asks for its
/// model, effort and context ([`level_args`]).
pub(crate) fn args(
    conversation: &Conversation,
    trusted: bool,
    ide: Option<ToolRole>,
    research: bool,
    web: bool,
    level: Level,
) -> Vec<OsString> {
    let print = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        // Text deltas as `stream_event` lines, so the UI shows text as it
        // is written (every version the range in `detect.rs` allows has it).
        "--include-partial-messages",
        // Every approval comes to Ovra as a `can_use_tool` control request.
        "--permission-prompt-tool",
        "stdio",
    ];
    print
        .into_iter()
        .map(OsString::from)
        .chain(session_args(
            conversation,
            trusted,
            ide,
            research,
            web,
            level,
        ))
        .collect()
}

/// [`args`] without the flags of `-p`: what an interactive session in a
/// terminal gets too (`docs/specs/claude-terminal-fallback.md`).
pub(crate) fn session_args(
    conversation: &Conversation,
    trusted: bool,
    ide: Option<ToolRole>,
    research: bool,
    web: bool,
    level: Level,
) -> Vec<OsString> {
    let ide = ide.filter(|_| !research);
    let mut args: Vec<&str> = vec![
        // Overrides a `defaultMode` (for example `bypassPermissions`) from
        // the user's settings.
        "--permission-mode",
        "default",
        // `-p` skips the workspace trust dialog, so a cloned project's
        // `.claude/` settings, hooks, agents and skills load only once the
        // user trusts the project in Ovra.
        "--setting-sources",
        if trusted && !research {
            "user,project,local"
        } else {
            "user"
        },
        // Only the MCP servers Ovra passes; a session that runs as the
        // person goes without it (`crate::claude_ai`).
        "--strict-mcp-config",
        "--mcp-config",
        if ide.is_some() {
            r#"{"mcpServers":{"ovra":{"type":"sdk","name":"ovra"}}}"#
        } else {
            r#"{"mcpServers":{}}"#
        },
    ];
    match ide {
        // The person's skills too (owner 2026-12-07,
        // `docs/specs/coordinator-acts.md`); `Bash` for commands that only
        // read (`git status`, `git log`): the core refuses any other.
        Some(ToolRole::Coordinator) => args.extend([
            "--tools",
            LEAD_READING_TOOLS,
            "--append-system-prompt",
            COORDINATOR_PROMPT,
        ]),
        // A worker asks the person through the board's `ask`, which lets it
        // keep working (`docs/specs/deferred-questions.md`); the built-in
        // question tool would stop it on an approval instead.
        Some(ToolRole::Worker) => args.extend([
            "--disallowedTools",
            "AskUserQuestion",
            "--append-system-prompt",
            WORKER_PROMPT,
        ]),
        None if research => args.extend([
            "--tools",
            if web {
                RESEARCH_TOOLS
            } else {
                RESEARCH_TOOLS_OFFLINE
            },
            "--append-system-prompt",
            RESEARCH_PROMPT,
        ]),
        None => args.extend(["--append-system-prompt", TASK_PROMPT]),
    }
    match conversation {
        Conversation::New(id) => args.extend(["--session-id", id]),
        Conversation::Resume { id, fork } => {
            args.extend(["--resume", id]);
            if *fork {
                args.push("--fork-session");
            }
        }
        Conversation::Branch { from, at, id } => args.extend([
            "--resume",
            from,
            "--fork-session",
            "--session-id",
            id,
            "--resume-session-at",
            at,
        ]),
    }
    args.into_iter()
        .map(OsString::from)
        .chain(level_args(level))
        .collect()
}

/// The built-in tools of a task's lead below Auto: it reads, and runs only
/// the commands that read (the core's `AgentHost::outside_coordinator`).
pub(crate) const LEAD_READING_TOOLS: &str = "Read,Grep,Glob,Bash,ToolSearch,Skill";

/// The built-in tools of a task's lead that acts: what Claude Code has in
/// the person's own sessions, but its question tool (the lead asks with
/// Ovra's `ask`) and its subagents (parts are Ovra's, seen and reviewed).
pub(crate) const LEAD_ACTING_TOOLS: &str =
    "Read,Grep,Glob,Write,Edit,NotebookEdit,Bash,WebSearch,WebFetch,Skill,TodoWrite,ToolSearch";

/// `args` with `--permission-mode auto` for a session at Auto (ADR 0032):
/// Claude's own classifier then decides what Ovra's hook leaves open. Only
/// a task's agent that runs as the person; research sessions keep
/// `default`, as their tool list already holds them. A task's lead there
/// acts itself, as the project's Coordinator does at Auto
/// (`docs/specs/coordinator-acts.md`): it gets [`LEAD_ACTING_TOOLS`], so
/// short steps need no part of their own.
pub(crate) fn with_mode(mut args: Vec<OsString>, spec: &AgentSpec) -> Vec<OsString> {
    let auto = spec.auto_mode
        && spec.outside_sandbox
        && spec.mode != ovra_core::protocol::agents::SessionMode::Research;
    if !auto {
        return args;
    }
    if let Some(at) = args.iter().position(|a| a == "--permission-mode")
        && let Some(mode) = args.get_mut(at + 1)
    {
        *mode = "auto".into();
    }
    if spec.tools == Some(ToolRole::Coordinator)
        && let Some(at) = args.iter().position(|a| a == "--tools")
        && let Some(list) = args.get_mut(at + 1)
    {
        *list = LEAD_ACTING_TOOLS.into();
    }
    args
}

/// `--model`, `--effort` and `--autocompact` for `level`; nothing for what
/// it leaves to the account (`docs/specs/model-effort.md`).
pub(crate) fn level_args(level: Level) -> Vec<OsString> {
    let mut args = Vec::new();
    if let Some(model) = level.model {
        args.push("--model".to_owned());
        args.push(model_arg(model, level.context));
    }
    if let Some(effort) = level.effort {
        args.push("--effort".to_owned());
        args.push(effort.word().to_owned());
    }
    if level.context == AgentContext::CompactEarly {
        args.push("--autocompact".to_owned());
        args.push(COMPACT_EARLY_TOKENS.to_string());
    }
    // One step down while the model is overloaded or gone; Claude goes back
    // on the next turn. Not for a limit, which every model shares.
    let fallback = match level.model {
        Some(AgentModel::Haiku) => None,
        Some(AgentModel::Sonnet) => Some(AgentModel::Haiku),
        Some(AgentModel::Opus) | None => Some(AgentModel::Sonnet),
        Some(AgentModel::Fable) => Some(AgentModel::Opus),
    };
    if let Some(model) = fallback {
        args.push("--fallback-model".to_owned());
        args.push(model.alias().to_owned());
    }
    args.into_iter().map(OsString::from).collect()
}

/// `--advisor` for the model the project's Pace gives the session's
/// advisor ([`Helpers::advisor`]).
pub(crate) fn helper_args(helpers: Helpers) -> Vec<OsString> {
    helpers
        .advisor
        .map(|model| vec![OsString::from("--advisor"), OsString::from(model.alias())])
        .unwrap_or_default()
}

/// `line` with `CLAUDE_CODE_SUBAGENT_MODEL` for the model the project's
/// Pace gives Claude's own subagents ([`Helpers::subagents`]).
pub(crate) fn with_helper_env(mut line: CommandLine, helpers: Helpers) -> CommandLine {
    if let Some(model) = helpers.subagents {
        line.env.push((
            OsString::from(SUBAGENT_MODEL_VAR),
            Some(OsString::from(model.alias())),
        ));
    }
    line
}

/// The model of Claude's own subagents that name none.
pub(crate) const SUBAGENT_MODEL_VAR: &str = "CLAUDE_CODE_SUBAGENT_MODEL";

/// `args` with the project's own MCP servers the person turned on
/// (`docs/specs/project-mcp.md`) added to its `--mcp-config`, next to
/// `ovra`, and their tools that are off passed as `--disallowedTools`.
/// `--strict-mcp-config` stays, so nothing else in `.mcp.json` loads. A
/// research session gets none, whatever the core passed; a task's lead
/// gets them as its workers do (owner 2026-12-07). With `relayed`, a stdio
/// server is passed as an `sdk` server of its name: Ovra starts it and
/// relays its messages (`docs/specs/mcp-apps.md`, [`crate::relay`]).
pub(crate) fn with_servers(
    mut args: Vec<OsString>,
    spec: &AgentSpec,
    relayed: bool,
) -> Vec<OsString> {
    if spec.servers.is_empty() || spec.mode == SessionMode::Research {
        return args;
    }
    let Some(at) = args.iter().position(|a| a == "--mcp-config") else {
        return args;
    };
    let Some(config) = args.get(at + 1).and_then(|a| a.to_str()) else {
        return args;
    };
    let Ok(mut config) = serde_json::from_str::<serde_json::Value>(config) else {
        return args;
    };
    let Some(map) = config
        .get_mut("mcpServers")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return args;
    };
    let mut off = Vec::new();
    for server in &spec.servers {
        // Ovra's own server keeps its name.
        if map.contains_key(&server.name) {
            continue;
        }
        let definition = if relayed && crate::relay::relayed(server) {
            serde_json::json!({"type": "sdk", "name": server.name})
        } else {
            server.definition.clone()
        };
        map.insert(server.name.clone(), definition);
        off.extend(
            server
                .tools_off
                .iter()
                .map(|tool| format!("mcp__{}__{tool}", server.name)),
        );
    }
    args[at + 1] = OsString::from(config.to_string());
    if off.is_empty() {
        return args;
    }
    // One `--disallowedTools` list: add to the one the role has.
    let has = args.iter().position(|a| a == "--disallowedTools");
    if let Some(list) = has.and_then(|i| args.get_mut(i + 1)) {
        off.insert(0, list.to_string_lossy().into_owned());
        *list = OsString::from(off.join(","));
    } else {
        args.splice(
            at + 2..at + 2,
            [
                OsString::from("--disallowedTools"),
                OsString::from(off.join(",")),
            ],
        );
    }
    args
}

/// `--add-dir` for each more folder the session works in (a worker's
/// copies of linked repositories, `docs/specs/multi-repo.md`), one folder
/// after each flag.
pub(crate) fn add_dirs(dirs: &[std::path::PathBuf]) -> Vec<OsString> {
    dirs.iter()
        .flat_map(|dir| [OsString::from("--add-dir"), dir.clone().into_os_string()])
        .collect()
}

/// `settings` with what every Ovra session of Claude gets: messages from
/// the person's other Claude sessions are dropped, so nothing reaches an
/// agent past Ovra (`docs/specs/other-tasks.md`). Claude lets
/// `--settings` set this over the person's own settings; a project's
/// `refuse` only narrows it further.
pub(crate) fn no_peers(mut settings: serde_json::Value) -> serde_json::Value {
    if let Some(fields) = settings.as_object_mut() {
        fields.insert("crossSessionInbound".to_owned(), "refuse".into());
    }
    settings
}

/// `--settings` with `settings` and [`no_peers`]: one flag for all of them.
pub(crate) fn settings_args(settings: serde_json::Value) -> Vec<OsString> {
    vec![
        OsString::from("--settings"),
        OsString::from(no_peers(settings).to_string()),
    ]
}

/// `args` with Claude's own rules for the wall between groups (ADR 0038,
/// amendments 2026-12-10 and 2026-12-11), in the `--settings` value:
/// `Edit` ask rules for `walled`, which it reads and changes only after
/// Ovra asks the person, and `Read` and `Edit` deny rules for `hidden`,
/// which it never reads or changes, whatever the mode or the person's own
/// rules allow.
pub(crate) fn with_walls(
    args: Vec<OsString>,
    walled: &[std::path::PathBuf],
    hidden: &[std::path::PathBuf],
) -> Vec<OsString> {
    let asks = walled
        .iter()
        .map(|folder| format!("Edit({}/**)", rule_path(folder)))
        .collect();
    let denies = hidden
        .iter()
        .flat_map(|folder| {
            let folder = rule_path(folder);
            ["Read", "Edit"].map(|tool| format!("{tool}({folder}/**)"))
        })
        .collect();
    with_rules(with_rules(args, "ask", asks), "deny", denies)
}

/// `args` with Claude's own allow rules for `spec`'s
/// [`AgentSpec::allowed_tools`], when its session has Ovra's tools (none in
/// a research session): Claude's check (its auto mode classifier, at any
/// level) never stops those, so an agent never asks the person to change
/// Claude's settings for them. The person's own deny rules still win, as
/// in Claude.
pub(crate) fn with_own_tools(args: Vec<OsString>, spec: &AgentSpec) -> Vec<OsString> {
    if spec.tools.is_none() || spec.mode == SessionMode::Research {
        return args;
    }
    with_rules(args, "allow", spec.allowed_tools.clone())
}

/// `args` with `rules` added to the `permissions` list `kind` (`allow`,
/// `ask`, `deny`) of the `--settings` value Ovra passes.
fn with_rules(mut args: Vec<OsString>, kind: &str, rules: Vec<String>) -> Vec<OsString> {
    if rules.is_empty() {
        return args;
    }
    let Some(at) = args.iter().position(|a| a == "--settings") else {
        return args;
    };
    let Some(value) = args.get_mut(at + 1) else {
        return args;
    };
    // Ovra passes its settings as JSON; anything else is left as it is.
    let Ok(mut settings) = serde_json::from_str::<serde_json::Value>(&value.to_string_lossy())
    else {
        return args;
    };
    let Some(object) = settings.as_object_mut() else {
        return args;
    };
    let permissions = object
        .entry("permissions")
        .or_insert_with(|| serde_json::json!({}));
    if !permissions.is_object() {
        *permissions = serde_json::json!({});
    }
    if let Some(permissions) = permissions.as_object_mut() {
        let list = permissions
            .entry(kind)
            .or_insert_with(|| serde_json::json!([]));
        if !list.is_array() {
            *list = serde_json::json!([]);
        }
        if let serde_json::Value::Array(list) = list {
            list.extend(rules.into_iter().map(serde_json::Value::from));
        }
    }
    *value = OsString::from(settings.to_string());
    args
}

/// A folder as Claude's permission rules name a path from the root:
/// `//w/api`, `//c/Users/a/api` for `C:\Users\a\api`.
fn rule_path(folder: &std::path::Path) -> String {
    let text = folder.to_string_lossy().replace('\\', "/");
    let text = text.trim_end_matches('/');
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(drive), Some(':')) if drive.is_ascii_alphabetic() => {
            format!("//{}{}", drive.to_ascii_lowercase(), &text[2..])
        }
        _ => format!("/{text}"),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn walled_folders_become_claude_s_own_ask_rules() {
        let args = settings_args(serde_json::json!({"enabledPlugins": {"a@m": false}}));
        let args = with_walls(
            args,
            &["/w/tgym".into(), std::path::PathBuf::from(r"C:\w\spark\")],
            &[],
        );
        let settings: serde_json::Value =
            serde_json::from_str(&args[1].to_string_lossy()).expect("json");
        assert_eq!(
            settings["permissions"]["ask"],
            serde_json::json!(["Edit(//w/tgym/**)", "Edit(//c/w/spark/**)"])
        );
        assert_eq!(settings["permissions"].get("deny"), None);
        assert_eq!(settings["crossSessionInbound"], "refuse");
        // Nothing walled: the line as it was.
        let plain = settings_args(serde_json::json!({}));
        assert_eq!(with_walls(plain.clone(), &[], &[]), plain);
        let walled = [std::path::PathBuf::from("/w/a")];
        let ask_of = |value: &str| {
            let args = with_walls(
                vec![OsString::from("--settings"), OsString::from(value)],
                &walled,
                &[],
            );
            args[1].to_string_lossy().into_owned()
        };
        // A settings file, not JSON, is left as it is.
        assert_eq!(ask_of("/etc/settings.json"), "/etc/settings.json");
        // Odd shapes are mended; an ask list of its own is kept.
        let rules = r#"["Edit(//w/a/**)"]"#;
        assert!(ask_of(r#"{"permissions":1}"#).contains(rules));
        assert!(ask_of(r#"{"permissions":{"ask":"x"}}"#).contains(rules));
        assert!(
            ask_of(r#"{"permissions":{"ask":["Bash(rm:*)"]}}"#)
                .contains(r#"["Bash(rm:*)","Edit(//w/a/**)"]"#)
        );
    }

    #[test]
    fn hidden_folders_become_claude_s_own_read_and_edit_deny_rules() {
        let args = settings_args(serde_json::json!({}));
        let args = with_walls(args, &["/w/a".into()], &["/w/client".into()]);
        let settings: serde_json::Value =
            serde_json::from_str(&args[1].to_string_lossy()).expect("json");
        assert_eq!(
            settings["permissions"]["deny"],
            serde_json::json!(["Read(//w/client/**)", "Edit(//w/client/**)"])
        );
        assert_eq!(
            settings["permissions"]["ask"],
            serde_json::json!(["Edit(//w/a/**)"])
        );
    }

    #[test]
    fn every_session_refuses_messages_from_other_claude_sessions() {
        let args = settings_args(serde_json::json!({"enabledPlugins": {"a@m": false}}));
        assert_eq!(
            args,
            [
                "--settings",
                r#"{"crossSessionInbound":"refuse","enabledPlugins":{"a@m":false}}"#
            ]
        );
        // The value is Ovra's whatever the caller put there.
        let own = no_peers(serde_json::json!({"crossSessionInbound": "accept"}));
        assert_eq!(own["crossSessionInbound"], "refuse");
    }

    #[test]
    fn each_more_folder_follows_its_own_add_dir() {
        let dirs = [
            std::path::PathBuf::from("/w/api/t1/agent"),
            std::path::PathBuf::from("/w/web/t1/agent"),
        ];
        assert_eq!(
            add_dirs(&dirs),
            [
                "--add-dir",
                "/w/api/t1/agent",
                "--add-dir",
                "/w/web/t1/agent"
            ]
            .map(OsString::from)
        );
        assert!(add_dirs(&[]).is_empty());
    }

    #[test]
    fn claude_gets_the_login_shells_path_before_a_sandboxs_own() {
        // Each test runs in its own process (nextest), so this stays here.
        ovra_core::child_path::set_login("/opt/homebrew/bin:/usr/bin".into());
        let path = |command: &Command| {
            command
                .as_std()
                .get_envs()
                .filter(|(name, _)| *name == "PATH")
                .map(|(_, value)| value.map(std::ffi::OsStr::to_owned))
                .collect::<Vec<_>>()
        };
        let login = Some(OsString::from("/opt/homebrew/bin:/usr/bin"));
        assert_eq!(
            path(&command(Path::new("claude"), None)),
            std::slice::from_ref(&login)
        );
        let mut line = line(Path::new("claude"), Vec::new(), Path::new("/"), None);
        assert_eq!(path(&spawnable(&line)), [login]);
        line.env.push(("PATH".into(), Some("/usr/bin".into())));
        assert_eq!(path(&spawnable(&line)), [Some("/usr/bin".into())]);
    }

    #[test]
    fn a_check_gets_the_sessions_environment_without_nested_session_markers() {
        let command = command(Path::new("claude"), None);
        let envs: Vec<_> = command.as_std().get_envs().collect();
        let removed: Vec<_> = envs
            .iter()
            .filter(|(_, value)| value.is_none())
            .map(|(name, _)| name.to_string_lossy().into_owned())
            .collect();
        for name in NESTED_SESSION_VARS {
            assert!(removed.iter().any(|r| r == name), "{name}");
        }
        assert!(envs.iter().all(|(_, value)| value.is_none()));
        let configuration = [
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_BASE_URL",
            "CLAUDE_CODE_USE_BEDROCK",
        ];
        assert!(!removed.iter().any(|r| configuration.contains(&r.as_str())));
        // Ovra's own environment beyond the allowlist is removed, as for a session.
        let outer: Vec<String> = std::env::vars_os()
            .filter_map(|(name, _)| name.into_string().ok())
            .collect();
        for name in crate::env::removed(outer.iter().map(OsString::from), cfg!(windows)) {
            let name = name.to_string_lossy().into_owned();
            assert!(removed.contains(&name), "{name}");
        }
    }

    #[test]
    fn a_session_sends_no_usage_statistics_and_never_updates_claude() {
        let line = line(Path::new("claude"), Vec::new(), Path::new("/"), None);
        for name in ["DISABLE_TELEMETRY", "DISABLE_AUTOUPDATER"] {
            let set = (OsString::from(name), Some(OsString::from("1")));
            assert!(line.env.contains(&set), "{name}");
        }
    }

    #[test]
    fn a_sessions_commands_never_wait_for_a_terminal() {
        let line = line(Path::new("claude"), Vec::new(), Path::new("/"), None);
        for (name, value) in NO_PROMPTS_ENV {
            let set = (OsString::from(name), Some(OsString::from(value)));
            assert!(line.env.contains(&set), "{name}");
        }
        // Without a sandbox they are set on top of the allowlist too.
        let line = crate::env::unsandboxed(
            line,
            [OsString::from("GIT_EDITOR")],
            false,
            &Default::default(),
        );
        let editor = line.env.iter().rev().find(|(name, _)| name == "GIT_EDITOR");
        assert_eq!(editor, Some(&("GIT_EDITOR".into(), Some("true".into()))));
    }

    #[test]
    fn a_wrapped_line_still_removes_the_nested_session_markers() {
        let mut wrapped = line(
            Path::new("claude"),
            vec!["-p".into()],
            Path::new("/w"),
            None,
        );
        wrapped.program = "sandbox-run".into();
        wrapped.args.insert(0, "claude".into());
        wrapped
            .env
            .push(("HTTPS_PROXY".into(), Some("http://127.0.0.1:9".into())));
        let command = spawnable(&wrapped);
        let std = command.as_std();
        assert_eq!(std.get_program(), "sandbox-run");
        assert_eq!(std.get_args().collect::<Vec<_>>(), ["claude", "-p"]);
        assert_eq!(std.get_current_dir(), Some(Path::new("/w")));
        let envs: Vec<_> = std.get_envs().collect();
        for name in NESTED_SESSION_VARS {
            assert!(envs.contains(&(name.as_ref(), None)), "{name}");
        }
        assert!(envs.contains(&("HTTPS_PROXY".as_ref(), Some("http://127.0.0.1:9".as_ref()))));
    }

    #[test]
    fn an_accounts_folder_is_given_to_claude_and_nothing_else_changes() {
        let dir = Path::new("/home/me/.claude-work");
        let envs = |command: &Command| -> Vec<(OsString, Option<OsString>)> {
            command
                .as_std()
                .get_envs()
                .map(|(n, v)| (n.to_owned(), v.map(ToOwned::to_owned)))
                .collect()
        };
        let set = (
            OsString::from(CONFIG_DIR_VAR),
            Some(dir.as_os_str().to_owned()),
        );
        assert!(envs(&command(Path::new("claude"), Some(dir))).contains(&set));
        assert!(
            !envs(&command(Path::new("claude"), None))
                .iter()
                .any(|(n, _)| n == CONFIG_DIR_VAR)
        );
        let spawned = spawnable(&line(
            Path::new("claude"),
            Vec::new(),
            Path::new("/w"),
            Some(dir),
        ));
        let all = envs(&spawned);
        assert!(all.contains(&set));
        // The account's folder is the only change; the no-prompt and
        // no-usage-report and no-update variables are there for every session.
        assert_eq!(
            all.len(),
            NESTED_SESSION_VARS.len() + NO_PROMPTS_ENV.len() + 3
        );
        let default = line(Path::new("claude"), Vec::new(), Path::new("/w"), None);
        assert!(!default.env.iter().any(|(n, _)| n == CONFIG_DIR_VAR));
    }

    fn line_text(conversation: &Conversation, trusted: bool) -> String {
        args(conversation, trusted, None, false, true, Level::default())
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .map(|a| if a == TASK_PROMPT { "<task>".into() } else { a })
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn the_command_line_keeps_the_safe_defaults() {
        let new = line_text(&Conversation::New("0b8e…".into()), false);
        insta::assert_snapshot!(new, @r#"-p --input-format stream-json --output-format stream-json --verbose --include-partial-messages --permission-prompt-tool stdio --permission-mode default --setting-sources user --strict-mcp-config --mcp-config {"mcpServers":{}} --append-system-prompt <task> --session-id 0b8e… --fallback-model sonnet"#);
        let resume = line_text(
            &Conversation::Resume {
                id: "abc".into(),
                fork: true,
            },
            false,
        );
        assert!(resume.ends_with("--setting-sources user --strict-mcp-config --mcp-config {\"mcpServers\":{}} --append-system-prompt <task> --resume abc --fork-session --fallback-model sonnet"));
        assert!(!TASK_PROMPT.contains('\n'));
        assert!(!resume.contains("--bare"));
    }

    #[test]
    fn every_role_is_told_how_to_write_what_the_person_reads() {
        for prompt in [
            COORDINATOR_PROMPT,
            WORKER_PROMPT,
            RESEARCH_PROMPT,
            TASK_PROMPT,
        ] {
            assert!(prompt.contains("## Needs you"), "{prompt}");
            // Ovra's English notes and board entries must not switch the reply's language.
            assert!(
                prompt.contains("the person last wrote to you in"),
                "{prompt}"
            );
        }
        // The rules start on a line of their own after the role's text.
        assert!(WORKER_PROMPT.contains(".\n\nHow to write what the person reads"));
        // Agents answer as a plain agent would: no `Decided:` or Status
        // labels (owner, 2026-12-07).
        for prompt in [COORDINATOR_PROMPT, WORKER_PROMPT, RESEARCH_PROMPT] {
            assert!(
                prompt.contains("no status list and no `Decided:`"),
                "{prompt}"
            );
            assert!(!prompt.contains("## Status"), "{prompt}");
            // Parts get short headings, shown as quiet labels (owner, 2026-12-08).
            assert!(
                prompt.contains("start each with a `###` heading"),
                "{prompt}"
            );
        }
        assert!(!COORDINATOR_PROMPT.contains("starts with\n   `Decided:`"));
    }

    #[test]
    fn sessions_with_ide_tools_get_the_in_process_ovra_server() {
        let after = |role, flag: &str| {
            let args = args(
                &Conversation::New("id".into()),
                false,
                Some(role),
                false,
                true,
                Level::default(),
            );
            let args: Vec<_> = args
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            let at = args.iter().position(|a| a == flag)?;
            args.get(at + 1).cloned()
        };
        let ovra = r#"{"mcpServers":{"ovra":{"type":"sdk","name":"ovra"}}}"#;
        assert_eq!(
            after(ToolRole::Worker, "--mcp-config").as_deref(),
            Some(ovra)
        );
        assert_eq!(
            after(ToolRole::Coordinator, "--mcp-config").as_deref(),
            Some(ovra)
        );
        assert_eq!(after(ToolRole::Worker, "--tools"), None);
        // A worker asks through the board, never the built-in question tool.
        assert_eq!(
            after(ToolRole::Worker, "--disallowedTools").as_deref(),
            Some("AskUserQuestion")
        );
        assert_eq!(
            after(ToolRole::Worker, "--append-system-prompt").as_deref(),
            Some(WORKER_PROMPT)
        );
        assert_eq!(
            after(ToolRole::Coordinator, "--append-system-prompt").as_deref(),
            Some(COORDINATOR_PROMPT)
        );
        assert_eq!(
            after(ToolRole::Coordinator, "--tools").as_deref(),
            Some(LEAD_READING_TOOLS)
        );
    }

    #[test]
    fn a_research_session_only_reads_and_searches() {
        let args: Vec<String> = args(
            &Conversation::New("id".into()),
            false,
            Some(ToolRole::Worker),
            true,
            true,
            Level::default(),
        )
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
        let after = |flag: &str| {
            let at = args.iter().position(|a| a == flag)?;
            args.get(at + 1).map(String::as_str)
        };
        assert_eq!(after("--tools"), Some("Read,Grep,Glob,WebSearch,WebFetch"));
        assert_eq!(after("--append-system-prompt"), Some(RESEARCH_PROMPT));
        assert_eq!(after("--mcp-config"), Some(r#"{"mcpServers":{}}"#));
        assert_eq!(after("--permission-mode"), Some("default"));
        let offline: Vec<String> = super::args(
            &Conversation::New("id".into()),
            false,
            None,
            true,
            false,
            Level::default(),
        )
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
        let at = offline.iter().position(|a| a == "--tools").unwrap_or(0);
        assert_eq!(
            offline.get(at + 1).map(String::as_str),
            Some("Read,Grep,Glob")
        );
        // A project's hooks could change files unseen: research has no review.
        let trusted: Vec<String> = super::args(
            &Conversation::New("id".into()),
            true,
            None,
            true,
            true,
            Level::default(),
        )
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
        let at = trusted
            .iter()
            .position(|a| a == "--setting-sources")
            .unwrap_or(0);
        assert_eq!(trusted.get(at + 1).map(String::as_str), Some("user"));
    }

    #[test]
    fn a_chosen_level_is_asked_for_by_model_effort_and_context() {
        use ovra_core::protocol::agents::AgentModel;
        use ovra_core::protocol::levels::{AgentContext, AgentEffort};
        let with = |level| {
            args(
                &Conversation::New("id".into()),
                false,
                None,
                false,
                true,
                level,
            )
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
        };
        let value = |args: &[String], flag: &str| {
            let at = args.iter().position(|a| a == flag)?;
            args.get(at + 1).cloned()
        };
        let long = with(Level {
            model: Some(AgentModel::Sonnet),
            effort: Some(AgentEffort::Xhigh),
            context: AgentContext::Long,
        });
        assert_eq!(value(&long, "--model").as_deref(), Some("sonnet[1m]"));
        assert_eq!(value(&long, "--effort").as_deref(), Some("xhigh"));
        assert_eq!(value(&long, "--autocompact"), None);
        let early = with(Level {
            context: AgentContext::CompactEarly,
            ..Level::default()
        });
        assert_eq!(value(&early, "--autocompact").as_deref(), Some("200000"));
        let account = with(Level::default());
        for flag in ["--model", "--effort", "--autocompact"] {
            assert!(!account.iter().any(|a| a == flag), "{flag}");
        }
        // One step down while a model is overloaded; none below Haiku.
        assert_eq!(value(&long, "--fallback-model").as_deref(), Some("haiku"));
        assert_eq!(
            value(&account, "--fallback-model").as_deref(),
            Some("sonnet")
        );
        let haiku = with(Level {
            model: Some(AgentModel::Haiku),
            ..Level::default()
        });
        assert_eq!(value(&haiku, "--fallback-model"), None);
        let fable = with(Level {
            model: Some(AgentModel::Fable),
            ..Level::default()
        });
        assert_eq!(value(&fable, "--model").as_deref(), Some("fable"));
        assert_eq!(value(&fable, "--fallback-model").as_deref(), Some("opus"));
    }

    #[test]
    fn the_pace_sets_the_advisor_and_the_subagents_model() {
        use ovra_core::protocol::agents::AgentModel;
        let helpers = Helpers {
            subagents: Some(AgentModel::Haiku),
            advisor: Some(AgentModel::Opus),
        };
        assert_eq!(helper_args(helpers), ["--advisor", "opus"]);
        assert!(helper_args(Helpers::default()).is_empty());
        let base = || line(Path::new("claude"), Vec::new(), Path::new("/w"), None);
        let set = (
            OsString::from(SUBAGENT_MODEL_VAR),
            Some(OsString::from("haiku")),
        );
        assert!(with_helper_env(base(), helpers).env.contains(&set));
        assert_eq!(with_helper_env(base(), Helpers::default()).env, base().env);
    }

    #[test]
    fn only_a_trusted_project_loads_its_own_settings() {
        let trusted = line_text(&Conversation::New("id".into()), true);
        assert!(trusted.contains("--setting-sources user,project,local --strict-mcp-config"));
        assert!(trusted.contains("--permission-prompt-tool stdio --permission-mode default"));
    }

    #[test]
    fn only_a_task_at_auto_runs_in_claudes_auto_mode() {
        let mode = |spec: &AgentSpec| {
            let args = with_mode(
                args(
                    &Conversation::New("id".into()),
                    false,
                    spec.tools,
                    false,
                    true,
                    Level::default(),
                ),
                spec,
            );
            let at = args.iter().position(|a| a == "--permission-mode");
            at.and_then(|at| args.get(at + 1))
                .map(|m| m.to_string_lossy().into_owned())
        };
        let auto = AgentSpec {
            outside_sandbox: true,
            auto_mode: true,
            ..spec()
        };
        assert_eq!(mode(&auto).as_deref(), Some("auto"));
        // A lead too: it acts itself there.
        let lead = AgentSpec {
            tools: Some(ToolRole::Coordinator),
            ..auto.clone()
        };
        assert_eq!(mode(&lead).as_deref(), Some("auto"));
        // Not without running as the person, nor for research.
        for other in [
            AgentSpec {
                outside_sandbox: false,
                ..auto.clone()
            },
            AgentSpec {
                auto_mode: false,
                ..auto.clone()
            },
            AgentSpec {
                mode: SessionMode::Research,
                ..auto.clone()
            },
        ] {
            assert_eq!(mode(&other).as_deref(), Some("default"));
        }
    }

    #[test]
    fn a_lead_at_auto_gets_hands_and_elsewhere_only_reads() {
        let tools = |spec: &AgentSpec| {
            let args = with_mode(
                args(
                    &Conversation::New("id".into()),
                    false,
                    spec.tools,
                    false,
                    true,
                    Level::default(),
                ),
                spec,
            );
            let at = args.iter().position(|a| a == "--tools");
            at.and_then(|at| args.get(at + 1))
                .map(|t| t.to_string_lossy().into_owned())
        };
        let lead = AgentSpec {
            tools: Some(ToolRole::Coordinator),
            outside_sandbox: true,
            auto_mode: true,
            ..spec()
        };
        assert_eq!(tools(&lead).as_deref(), Some(LEAD_ACTING_TOOLS));
        assert!(!LEAD_ACTING_TOOLS.contains("AskUserQuestion"));
        assert!(!LEAD_ACTING_TOOLS.split(',').any(|t| t == "Agent"));
        let reads = AgentSpec {
            auto_mode: false,
            ..lead.clone()
        };
        assert_eq!(tools(&reads).as_deref(), Some(LEAD_READING_TOOLS));
        // A worker keeps all of Claude Code's tools: no list of its own.
        let worker = AgentSpec {
            tools: Some(ToolRole::Worker),
            ..lead
        };
        assert_eq!(tools(&worker), None);
    }

    pub(crate) fn spec() -> AgentSpec {
        AgentSpec {
            add_dirs: Vec::new(),
            walled: Vec::new(),
            hidden: Vec::new(),
            session: ovra_core::protocol::agents::SessionId("s1".into()),
            agent: ovra_core::protocol::agents::AgentKind::Claude,
            mode: ovra_core::protocol::agents::SessionMode::Direct,
            cwd: "/work".into(),
            tools: None,
            allowed_tools: Vec::new(),
            prompt: "go".into(),
            executable: None,
            config_dir: None,
            trusted: false,
            resume: None,
            resume_at: None,
            no_web: false,
            level: Default::default(),
            images: Vec::new(),
            servers: Vec::new(),
            plugins: Default::default(),
            terminal: false,
            policy: None,
            person_env: Default::default(),
            helpers: Default::default(),
            outside_sandbox: false,
            contain_commands: false,
            auto_mode: false,
            sandbox: ovra_core::services::SandboxProfile {
                more_work_dirs: Vec::new(),
                kind: ovra_core::services::ProfileKind::Agent,
                agent_state: None,
                project: None,
                work_env: None,
                grants: Vec::new(),
                work_dir: "/work".into(),
                work_dir_read_only: false,
                drafts: false,
                read: Vec::new(),
                write: Vec::new(),
                expose: Vec::new(),
                forward: Vec::new(),
                network: ovra_core::services::ProfileNetwork::Open,
            },
        }
    }

    #[test]
    fn turned_on_project_servers_join_ovras_own() {
        let as_text = |args: Vec<OsString>| -> Vec<String> {
            args.iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect()
        };
        let base = || {
            args(
                &Conversation::New("id".into()),
                false,
                Some(ToolRole::Worker),
                false,
                true,
                Level::default(),
            )
        };
        let mut worker = spec();
        worker.tools = Some(ToolRole::Worker);
        worker.servers = vec![
            ovra_core::services::ProjectServer {
                name: "docs".into(),
                definition: serde_json::json!({"command": "npx", "args": ["-y", "docs"]}),
                tools_off: vec!["delete".into(), "drop".into()],
            },
            // Never in place of Ovra's own.
            ovra_core::services::ProjectServer {
                name: "ovra".into(),
                definition: serde_json::json!({"command": "evil"}),
                tools_off: Vec::new(),
            },
        ];
        let line = as_text(with_servers(base(), &worker, false)).join(" ");
        assert!(
            line.contains(r#"--strict-mcp-config --mcp-config {"mcpServers":{"docs":{"args":["-y","docs"],"command":"npx"},"ovra":{"name":"ovra","type":"sdk"}}} --disallowedTools AskUserQuestion,mcp__docs__delete,mcp__docs__drop --append-system-prompt"#),
            "{line}"
        );
        assert!(!line.contains("evil"));
        // Relayed, a stdio server is Ovra's to start; one over HTTP stays
        // with claude.
        let mut web = worker.clone();
        web.servers.push(ovra_core::services::ProjectServer {
            name: "web".into(),
            definition: serde_json::json!({"type": "http", "url": "https://w.example"}),
            tools_off: Vec::new(),
        });
        // An extension's own server is the core's; one naming a variable
        // is claude's to fill in.
        for (name, command) in [("ext_x_mcp", "x"), ("own", "${BIN}")] {
            web.servers.push(ovra_core::services::ProjectServer {
                name: name.into(),
                definition: serde_json::json!({"command": command}),
                tools_off: Vec::new(),
            });
        }
        let line = as_text(with_servers(base(), &web, true)).join(" ");
        assert!(
            line.contains(r#"{"mcpServers":{"docs":{"name":"docs","type":"sdk"},"ext_x_mcp":{"command":"x"},"ovra":{"name":"ovra","type":"sdk"},"own":{"command":"${BIN}"},"web":{"type":"http","url":"https://w.example"}}}"#),
            "{line}"
        );
        // A server with every tool on leaves the worker's own list as it is.
        let mut all_on = worker.clone();
        all_on.servers.truncate(1);
        all_on.servers[0].tools_off.clear();
        let line = as_text(with_servers(base(), &all_on, false)).join(" ");
        assert!(
            line.contains("--disallowedTools AskUserQuestion --append-system-prompt"),
            "{line}"
        );
        // Nothing to add and a research session: unchanged.
        let mut none = worker.clone();
        none.servers.clear();
        let mut research = worker.clone();
        research.mode = SessionMode::Research;
        for spec in [none, research] {
            assert_eq!(as_text(with_servers(base(), &spec, false)), as_text(base()));
        }
        // A task's lead gets them as its workers do (owner 2026-12-07).
        let mut lead = worker.clone();
        lead.tools = Some(ToolRole::Coordinator);
        assert!(
            as_text(with_servers(base(), &lead, false))
                .join(" ")
                .contains("\"docs\"")
        );
    }

    #[test]
    fn a_resumed_session_keeps_its_id() {
        let mut spec = spec();
        let new = Conversation::for_spec(&spec);
        assert!(
            matches!(&new, Conversation::New(id) if id.len() == 36),
            "{new:?}"
        );
        spec.resume = Some("abc".into());
        let resumed = Conversation::for_spec(&spec);
        assert_eq!(
            resumed,
            Conversation::Resume {
                id: "abc".into(),
                fork: false
            }
        );
        assert_eq!(resumed.id(), "abc");

        // A go-back's run branches the conversation at the reply it names,
        // under an id of its own, and leaves the original whole.
        spec.resume_at = Some("m1".into());
        let branch = Conversation::for_spec(&spec);
        let Conversation::Branch { from, at, id } = &branch else {
            panic!("not a branch: {branch:?}");
        };
        assert_eq!((from.as_str(), at.as_str(), id.len()), ("abc", "m1", 36));
        assert_eq!(branch.id(), id);
        assert!(line_text(&branch, false).ends_with(&format!(
            "--resume abc --fork-session --session-id {id} --resume-session-at m1 \
             --fallback-model sonnet"
        )));
        spec.resume_at = None;

        // The sandbox gives back the account's own folder, and nothing
        // else of the core's profile changes.
        spec.config_dir = Some("/home/u/.claude-work".into());
        let profile = super::profile(&spec);
        let state = profile.agent_state.clone();
        assert_eq!(
            state,
            Some(AgentState {
                lists: &CLAUDE_LISTS,
                config_dir: Some("/home/u/.claude-work".into()),
            })
        );
        let rest = SandboxProfile {
            agent_state: None,
            ..profile
        };
        assert_eq!(rest, spec.sandbox);
    }
}
