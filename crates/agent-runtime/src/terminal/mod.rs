//! Claude sessions in a terminal (`docs/specs/claude-terminal-fallback.md`):
//! the interactive `claude` in a pseudo-terminal, for when `claude -p` stops
//! counting against the person's plan. There is no control channel: Claude
//! asks in its own prompt, which the person answers on the session's screen.
//! Ovra's program runs as Claude's `command` hooks; they decide `PreToolUse`
//! from the project's rules alone and write every hook to an events file,
//! which gives the transcript its prompts, tool calls and turn ends.

mod events;
mod hook;
mod pty;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ovra_core::protocol::agents::{AgentStatus, Capabilities, SessionMode};
use ovra_core::protocol::terminals::TermSize;
use ovra_core::services::{AgentHost, AgentSpec, CommandLine, Sandbox, SessionPlugins};
use serde_json::json;
use tokio::sync::mpsc;

pub use hook::claude_hook_if_asked;

use crate::launch::{self, Conversation};

/// What a Claude session in a terminal can do: no Ovra approvals, IDE
/// tools, streamed text or usage. Interrupting is the person's Esc on the
/// screen until Ovra's own is verified on the real CLI.
pub(crate) const CAPABILITIES: Capabilities = Capabilities {
    approvals: false,
    enforced_policy: false,
    ide_tools: false,
    read_only_role: false,
    resume: true,
    fork: true,
    interrupt: false,
    text_deltas: false,
    subagents: false,
    usage: false,
    cost: false,
    billing: false,
    accounts: true,
    images: false,
    folder_when_allowed: false,
};

/// How long Claude may take to run its first hook. It is the proof that
/// Claude runs Ovra's hooks at all, and may wait for the person to answer
/// Claude Code's own folder trust question first.
const CHECK_IN: Duration = Duration::from_secs(600);
/// How often the events file is read.
const POLL: Duration = Duration::from_millis(50);
/// The screen's size until the person's view says otherwise.
const START_SIZE: TermSize = TermSize {
    cols: 120,
    rows: 32,
};
/// How long a hook may run; Ovra's answers in milliseconds.
const HOOK_TIMEOUT_SECS: u64 = 30;
/// The hooks Claude runs Ovra's program for. Only events every supported
/// version knows: an unknown one would fail the settings.
const HOOKS: [&str; 6] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "Stop",
    "SessionEnd",
];

/// What the core asks of a running terminal session.
#[derive(Debug)]
pub(crate) enum Command {
    Send(String),
    Keys(String),
    Resize(TermSize),
    Stop,
}

/// The session's own folder, read-only in the sandbox: `rules/` and
/// `events/`, whose one file alone is writable, removed when the session
/// ends.
#[derive(Debug)]
struct Folder(PathBuf);

impl Folder {
    /// The folder, the events file as Ovra made it (read through this
    /// handle, it stays that file whatever the agent puts at its path) and
    /// the digest of the rules.
    fn create(rules: &hook::Rules) -> std::io::Result<(Self, std::fs::File, String)> {
        let root = std::env::temp_dir().join(format!("ovra-claude-{}", uuid::Uuid::new_v4()));
        create_private(&root)?;
        let folder = Self(root);
        for sub in ["rules", "events"] {
            create_private(&folder.0.join(sub))?;
        }
        let events = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(hook::events_file(&folder.0))?;
        let rules = hook::Rules {
            events: hook::identity(&events.metadata()?),
            ..rules.clone()
        };
        let rules = serde_json::to_vec(&rules).map_err(std::io::Error::other)?;
        std::fs::write(hook::rules_file(&folder.0), &rules)?;
        Ok((folder, events, hook::digest(&rules)))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A folder only Ovra's user can enter.
fn create_private(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    let builder = {
        let mut builder = std::fs::DirBuilder::new();
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder
    };
    #[cfg(not(unix))]
    let builder = std::fs::DirBuilder::new();
    builder.create(path)
}

/// The rules the hook decides from.
fn rules(spec: &AgentSpec) -> Option<hook::Rules> {
    let only = (spec.mode == SessionMode::Research).then(|| {
        let tools = if spec.no_web {
            launch::RESEARCH_TOOLS_OFFLINE
        } else {
            launch::RESEARCH_TOOLS
        };
        tools.split(',').map(str::to_owned).collect()
    });
    Some(hook::Rules {
        cwd: spec.cwd.clone(),
        policy: spec.policy.clone()?,
        only,
        events: None,
    })
}

/// The `--settings` JSON: Ovra's program as every hook, hooks on whatever
/// the person's settings say, and no way into bypass mode. `rules`: the
/// digest of the rules file, which the hook checks.
fn settings(program: &Path, folder: &Path, rules: &str) -> serde_json::Value {
    let command = format!(
        "{} {} {} {}",
        quoted(program.as_os_str()),
        hook::FLAG,
        quoted(folder.as_os_str()),
        quoted(std::ffi::OsStr::new(rules))
    );
    let hook = json!([{"matcher": "*", "hooks": [
        {"type": "command", "command": command, "timeout": HOOK_TIMEOUT_SECS}
    ]}]);
    let hooks: serde_json::Map<String, serde_json::Value> = HOOKS
        .iter()
        .map(|event| ((*event).to_owned(), hook.clone()))
        .collect();
    json!({
        "hooks": hooks,
        "disableAllHooks": false,
        "permissions": {"disableBypassPermissionsMode": "disable"},
    })
}

/// `text` as one word for a POSIX shell.
fn quoted(text: &std::ffi::OsStr) -> String {
    format!("'{}'", text.to_string_lossy().replace('\'', r"'\''"))
}

/// Lines that start like a command in Claude's prompt box: `!` runs a
/// shell command without a tool call, `/` a slash command, `#` and `&`
/// are shortcuts of their own.
const COMMAND_STARTS: [char; 4] = ['!', '/', '#', '&'];

/// `text` as Ovra pastes it into Claude's prompt box: only printable text,
/// line breaks and tabs, and no line that starts like a command (it gets an
/// invisible word joiner first). A paste of other people's text must never
/// type keys of its own.
pub(crate) fn sanitized(text: &str) -> String {
    let printable: String = text
        .chars()
        .filter(|c| *c == '\n' || *c == '\t' || !c.is_control())
        .collect();
    printable
        .split('\n')
        .map(|line| {
            if line.trim_start().starts_with(COMMAND_STARTS) {
                format!("\u{2060}{line}")
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The keys that paste `text` into the prompt box, and with `enter` send
/// it. Only the task's own prompt is sent this way; any later message
/// waits for the person's Enter on the screen, where Claude may be asking
/// something an Enter would answer.
/// Such a message starts with a word joiner, so a lone "2" never reads as
/// a menu's shortcut.
fn paste(text: &str, enter: bool) -> String {
    let text = sanitized(text);
    if enter {
        format!("\u{1b}[200~{text}\u{1b}[201~\r")
    } else if text.starts_with('\u{2060}') {
        format!("\u{1b}[200~{text}\u{1b}[201~")
    } else {
        format!("\u{1b}[200~\u{2060}{text}\u{1b}[201~")
    }
}

/// The command line of a terminal session: `claude` without `-p`, with
/// Ovra's hooks in its settings.
fn line(
    executable: &Path,
    spec: &AgentSpec,
    conversation: &Conversation,
    program: &Path,
    folder: &Path,
    rules: &str,
) -> CommandLine {
    let mut args = launch::with_servers(
        launch::session_args(
            conversation,
            spec.trusted,
            None,
            spec.mode == SessionMode::Research,
            !spec.no_web,
            spec.level,
        ),
        spec,
        false,
    );
    args.push(OsString::from("--settings"));
    let mut settings = settings(program, folder, rules);
    // Plugins turned off here stay off, and none is turned on: a terminal
    // session's hooks are not Ovra's to see (`docs/specs/plugins.md`).
    let narrow = SessionPlugins {
        widen: false,
        ..spec.plugins.clone()
    };
    let account = crate::market::account(spec.config_dir.clone());
    let enabled = crate::plugins::enabled(&narrow, account.as_deref());
    if !enabled.is_empty() {
        settings["enabledPlugins"] = serde_json::Value::Object(enabled);
    }
    args.push(OsString::from(launch::no_peers(settings).to_string()));
    // The wall between groups holds in a terminal too (ADR 0038).
    let args = launch::with_walls(args, &spec.walled, &spec.hidden);
    let mut line = launch::line(executable, args, &spec.cwd, spec.config_dir.as_deref());
    line.env.push((
        OsString::from("TERM"),
        Some(OsString::from("xterm-256color")),
    ));
    line
}

/// Runs one terminal session from version check to exit; returns its
/// final state. `program` is the hook: Ovra's own program.
pub(crate) async fn session(
    executable: PathBuf,
    sandbox: &dyn Sandbox,
    spec: AgentSpec,
    conversation: Conversation,
    program: PathBuf,
    host: AgentHost,
    commands: mpsc::UnboundedReceiver<Command>,
) -> AgentStatus {
    let failed = |message: String| AgentStatus::Failed { message };
    if !spec.add_dirs.is_empty() {
        return failed("Claude in a terminal works in one repository only".to_owned());
    }
    let Some(rules) = rules(&spec) else {
        return failed("Ovra has no rules for this session's hook".to_owned());
    };
    if [executable.as_os_str(), program.as_os_str()]
        .iter()
        .any(|p| p.to_str().is_none())
        || std::env::temp_dir().to_str().is_none()
    {
        return failed("Claude in a terminal needs paths that are valid text".to_owned());
    }
    let (folder, events, digest) = match Folder::create(&rules) {
        Ok(made) => made,
        Err(e) => return failed(format!("could not prepare the session's folder: {e}")),
    };
    let line = line(
        &executable,
        &spec,
        &conversation,
        &program,
        &folder.0,
        &digest,
    );
    let mut profile_spec = spec.clone();
    // The whole folder read-only, so the agent can neither rename it nor
    // put other rules in its place; then its one writable file.
    profile_spec.sandbox.read.push(folder.0.clone());
    profile_spec
        .sandbox
        .write
        .push(hook::events_file(&folder.0));
    let line = match crate::contained(
        sandbox,
        &profile_spec,
        &launch::profile(&profile_spec),
        line,
    ) {
        Ok((line, report)) => {
            host.sandboxed(report);
            line
        }
        Err(message) => return failed(message),
    };
    let terminal = match pty::Terminal::spawn(&line, START_SIZE) {
        Ok(terminal) => terminal,
        Err(e) => return failed(format!("could not start {}: {e}", executable.display())),
    };
    if let Some(pid) = terminal.pid() {
        host.process(pid);
    }
    let ended = run(
        terminal,
        events::Tail::new(events),
        &host,
        spec.prompt,
        commands,
    )
    .await;
    drop(folder);
    ended
}

/// Plays the session until its process ends.
async fn run(
    mut terminal: pty::Terminal,
    mut tail: events::Tail,
    host: &AgentHost,
    prompt: String,
    mut commands: mpsc::UnboundedReceiver<Command>,
) -> AgentStatus {
    let mut state = events::State::default();
    let mut first = Some(prompt);
    // Messages that came before Claude checked in.
    let mut held: Vec<String> = Vec::new();
    let mut stopped = false;
    let deadline = tokio::time::Instant::now() + CHECK_IN;
    let mut poll = tokio::time::interval(POLL);
    loop {
        tokio::select! {
            output = terminal.output() => match output {
                Some(text) => host.screen(&text),
                None => break,
            },
            _ = poll.tick() => {
                match tail.read() {
                    Ok(events) => {
                        for event in events {
                            state.apply(host, &event);
                        }
                    }
                    Err(why) => {
                        terminal.kill();
                        return AgentStatus::Failed { message: why };
                    }
                }
                if state.checked_in() {
                    if let Some(prompt) = first.take() {
                        host.status(AgentStatus::Working);
                        terminal.write(&paste(&prompt, true));
                        for text in held.drain(..) {
                            terminal.write(&paste(&text, false));
                        }
                    }
                } else if tokio::time::Instant::now() >= deadline {
                    terminal.kill();
                    return AgentStatus::Failed {
                        message: "Claude did not run Ovra's hooks, so Ovra stopped it. Check that \
                                  hooks are not turned off in Claude's settings (disableAllHooks, \
                                  allowManagedHooksOnly)."
                            .to_owned(),
                    };
                }
            },
            command = commands.recv() => match command {
                // Never before the check-in: Claude may still show its own
                // folder trust question, or run without Ovra's hooks.
                Some(Command::Send(text)) if first.is_some() => held.push(text),
                Some(Command::Send(text)) => terminal.write(&paste(&text, false)),
                Some(Command::Keys(keys)) => terminal.write(&keys),
                Some(Command::Resize(size)) => terminal.resize(size),
                Some(Command::Stop) | None => {
                    stopped = true;
                    terminal.kill();
                }
            },
        }
    }
    // What the hooks wrote last.
    for event in tail.read().unwrap_or_default() {
        state.apply(host, &event);
    }
    match terminal.wait().await {
        _ if stopped => AgentStatus::Stopped,
        Ok(true) => AgentStatus::Stopped,
        Ok(false) if !state.checked_in() => AgentStatus::Failed {
            message: "claude ended before it ran Ovra's hooks; its screen says why".to_owned(),
        },
        Ok(false) => AgentStatus::Failed {
            message: "claude exited with an error; its screen says why".to_owned(),
        },
        Err(e) => AgentStatus::Failed {
            message: format!("claude did not exit cleanly: {e}"),
        },
    }
}

#[cfg(test)]
mod tests;
