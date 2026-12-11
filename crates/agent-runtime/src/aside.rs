//! Side questions (`docs/specs/side-questions.md`): one `claude -p` that
//! branches the running session's conversation (`--resume <id>
//! --fork-session`), keeps nothing on disk (`--no-session-persistence`),
//! may only read the project and answers once, in the session's own
//! sandbox.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use ovra_core::protocol::agents::{Activity, AgentMessage};
use ovra_core::protocol::levels::Level;
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{AgentSpec, Conversed, Partial, Progress, Result, Sandbox};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStderr, ChildStdout};

use crate::{detect, launch};

/// What the branch is told, after Claude Code's own system prompt. One
/// line, so it gets through `cmd.exe` when `claude` is a `.cmd` script.
const PROMPT: &str = include_str!("../../../agents/roles/aside.md").trim_ascii_end();

/// How long an answer may take before Ovra gives up on it.
const TIMEOUT: Duration = Duration::from_secs(180);

/// How long a Coordinator's turn that acts ([`acts`]) may take: it may
/// write files, run commands and start its own subagents.
const ACTING_TIMEOUT: Duration = Duration::from_secs(20 * 60);

/// The built-in tools of a Coordinator's turn that acts: what Claude Code
/// has in the person's own sessions, but its question tool (nobody answers
/// one in `-p`). `ToolSearch` loads the tools that wait for a search.
pub(crate) const ACTING_TOOLS: &str = "Read,Grep,Glob,Write,Edit,NotebookEdit,Bash,WebSearch,WebFetch,Skill,Agent,TodoWrite,ToolSearch";

/// Whether `spec` is a Coordinator's turn that acts as Claude Code does in
/// auto mode (`docs/specs/coordinator-acts.md`): the core asks for it with
/// a session in the project's folder, outside the sandbox, at Auto.
pub(crate) fn acts(spec: &AgentSpec) -> bool {
    spec.auto_mode
        && spec.outside_sandbox
        && spec.mode == ovra_core::protocol::agents::SessionMode::Direct
}

/// How much of a `json` answer's output Ovra reads.
const MAX_OUTPUT: u64 = 1 << 20;

/// The arguments for a side question on conversation `id`. Like a
/// session's (`launch::args`), it never passes `--bare` and loads only the
/// user's own settings and no MCP server. `--tools` comes last: if a
/// shell drops an empty value, `claude` refuses the missing one instead
/// of starting with every tool.
/// A side question may open the files it is asked about ([`READ_TOOLS`])
/// unless `reads` is false:
/// `-p` has no one to ask, so a read Claude Code would ask about (a file
/// outside the folder) is refused, and the session's sandbox keeps the work
/// dir read-only. Without `id`, the question starts a new conversation,
/// carries its own instructions and gets no tool (`ask_once`).
pub(crate) fn args(id: Option<&str>, level: Level, reads: bool) -> Vec<OsString> {
    let mut args = vec![
        "-p",
        "--output-format",
        "json",
        "--permission-mode",
        "default",
        "--setting-sources",
        "user",
        "--strict-mcp-config",
        "--mcp-config",
        r#"{"mcpServers":{}}"#,
    ];
    if let Some(id) = id {
        args.extend(["--resume", id, "--fork-session"]);
    }
    args.push("--no-session-persistence");
    if id.is_some() {
        args.extend(["--append-system-prompt", PROMPT]);
    }
    let mut args: Vec<OsString> = args.into_iter().map(OsString::from).collect();
    args.extend(crate::launch::settings_args(serde_json::json!({})));
    args.extend(crate::launch::level_args(level));
    let tools = if id.is_some() && reads {
        READ_TOOLS
    } else {
        ""
    };
    args.extend(["--tools", tools].map(OsString::from));
    args
}

/// The built-in tools that only read the project.
const READ_TOOLS: &str = "Read,Grep,Glob";

fn failed(message: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::Internal, message)
}

/// Asks `spec.prompt` in a branch of `spec.resume`, or in a new
/// conversation without it, with `executable` or the `claude` found on the
/// system.
/// A side question whose spec carries a policy reads nothing: the core
/// passes one only when a project rule asks about or refuses reads, which
/// this `claude -p` would never show it.
pub(crate) async fn answer(
    executable: Option<PathBuf>,
    sandbox: Arc<dyn Sandbox>,
    spec: AgentSpec,
) -> Result<String> {
    let args = args(spec.resume.as_deref(), spec.level, spec.policy.is_none());
    run(executable, sandbox, spec, args).await
}

/// The arguments for the Coordinator's answer to the person
/// (`docs/specs/coordinator-answers.md`): a new conversation that is not
/// kept, like [`args`] without `id`, with only the tools that read. The
/// prompt carries its own instructions. `-p` has no one to ask, so a call
/// Claude Code would ask about (a file outside the folder) is refused.
pub(crate) fn lookup_args(level: Level) -> Vec<OsString> {
    let mut args = args(None, level, false);
    let empty = args.pop();
    debug_assert_eq!(empty.as_deref(), Some(std::ffi::OsStr::new("")));
    args.push(OsString::from(READ_TOOLS));
    args
}

/// Asks `spec.prompt` once with `args`, answering with the result text.
pub(crate) async fn run(
    executable: Option<PathBuf>,
    sandbox: Arc<dyn Sandbox>,
    spec: AgentSpec,
    args: Vec<OsString>,
) -> Result<String> {
    let run = async {
        let (mut child, stdout, stderr) =
            spawn(executable, sandbox, spec, args, Vec::new()).await?;
        let (mut out, mut err) = (Vec::new(), String::new());
        let (mut stdout, mut stderr) = (stdout.take(MAX_OUTPUT), stderr.take(MAX_OUTPUT));
        let (read, _) = tokio::join!(
            stdout.read_to_end(&mut out),
            stderr.read_to_string(&mut err),
        );
        read.map_err(|e| failed(format!("could not read claude's answer: {e}")))?;
        if out.len() as u64 >= MAX_OUTPUT {
            // Dropping `child` kills it with its commands; it would block on
            // a full pipe.
            return Err(failed("the agent's answer was too long"));
        }
        let exit = child
            .wait()
            .await
            .map_err(|e| failed(format!("claude did not exit cleanly: {e}")))?;
        parse(&out, exit.success(), &err)
    };
    tokio::time::timeout(TIMEOUT, run)
        .await
        .map_err(|_| failed("the agent took too long to answer"))?
}

/// [`run`] with `--output-format stream-json`: tells `partial` the text of
/// the message being written each time it grows, and answers with the
/// result text as [`run`] does.
pub(crate) async fn run_streaming(
    executable: Option<PathBuf>,
    sandbox: Arc<dyn Sandbox>,
    spec: AgentSpec,
    args: Vec<OsString>,
    partial: Partial,
) -> Result<String> {
    let (result, success, err) =
        stream(executable, sandbox, spec, (args, Vec::new()), partial).await?;
    parse(result.unwrap_or_default().as_bytes(), success, &err)
}

/// [`run_streaming`] in a conversation that is kept (ADR 0028): answers
/// with the conversation's id and the context the turn read, from the
/// result line.
/// `env` adds to the session's variables.
pub(crate) async fn run_kept(
    executable: Option<PathBuf>,
    sandbox: Arc<dyn Sandbox>,
    spec: AgentSpec,
    (args, env): (Vec<OsString>, Env),
    partial: Partial,
) -> Result<Conversed> {
    let (result, success, err) = stream(executable, sandbox, spec, (args, env), partial).await?;
    let result = result.unwrap_or_default();
    let text = parse(result.as_bytes(), success, &err)?;
    Ok(kept(&result, text))
}

/// The conversation's id and the context the turn read, from the result
/// line of `claude -p`.
fn kept(result: &str, text: String) -> Conversed {
    let conversation = serde_json::from_str::<serde_json::Value>(result)
        .ok()
        .and_then(|v| v.get("session_id")?.as_str().map(str::to_owned));
    let context_tokens = match crate::wire::parse(result) {
        // Without the last call's usage, the turn's whole input: more than
        // the context when it used tools, so a new conversation comes early.
        crate::wire::Incoming::TurnEnd { usage, .. } => usage
            .context_tokens
            .unwrap_or(usage.input_tokens + usage.output_tokens),
        _ => 0,
    };
    Conversed {
        text,
        conversation,
        context_tokens,
    }
}

/// Runs `claude` with `args` and reads its `stream-json`, telling
/// `partial` the text so far: the result line, whether it exited well and
/// what it wrote on stderr.
async fn stream(
    executable: Option<PathBuf>,
    sandbox: Arc<dyn Sandbox>,
    spec: AgentSpec,
    (args, env): (Vec<OsString>, Env),
    partial: Partial,
) -> Result<(Option<String>, bool, String)> {
    let limit = if acts(&spec) { ACTING_TIMEOUT } else { TIMEOUT };
    let run = async {
        let (mut child, stdout, stderr) = spawn(executable, sandbox, spec, args, env).await?;
        let mut err = String::new();
        let mut stderr = stderr.take(MAX_OUTPUT);
        let read = read_stream(BufReader::new(stdout), &partial);
        let (result, _) = tokio::join!(read, stderr.read_to_string(&mut err));
        let result = result?;
        let exit = child
            .wait()
            .await
            .map_err(|e| failed(format!("claude did not exit cleanly: {e}")))?;
        Ok((result, exit.success(), err))
    };
    tokio::time::timeout(limit, run)
        .await
        .map_err(|_| failed("the agent took too long to answer"))?
}

/// The longest `stream-json` line Ovra reads whole. A longer one is a
/// tool's output (a file read, a command's log), never text or the result:
/// its rest is skipped.
const MAX_LINE: u64 = 4 << 20;

/// Reads a turn's `stream-json` to its end, telling `partial` the text of
/// the message being written: the result line. The whole stream has no
/// cap: a turn that acts may read and run much more than a megabyte, and
/// only one line is held at a time.
async fn read_stream<R: AsyncBufRead + Unpin>(
    mut reader: R,
    partial: &Partial,
) -> Result<Option<String>> {
    let (mut text, mut result, mut line) = (String::new(), None, Vec::new());
    // The calls running now, oldest first: the last is what it does.
    let mut open: Vec<(String, Activity)> = Vec::new();
    let tell = |text: &str, open: &[(String, Activity)]| {
        partial(Progress {
            text,
            doing: open.last().map(|(_, a)| a),
        });
    };
    loop {
        line.clear();
        let read = (&mut reader)
            .take(MAX_LINE)
            .read_until(b'\n', &mut line)
            .await
            .map_err(|e| failed(format!("could not read claude's answer: {e}")))?;
        if read == 0 {
            return Ok(result);
        }
        if line.last() == Some(&b'\n') {
            line.pop();
        } else if read as u64 == MAX_LINE {
            skip_line(&mut reader)
                .await
                .map_err(|e| failed(format!("could not read claude's answer: {e}")))?;
            continue;
        }
        let Ok(line) = std::str::from_utf8(&line) else {
            continue;
        };
        match streamed(line) {
            Streamed::Text(more) => {
                // Writing again: whatever ran is over, even when its
                // result's line was too long to read.
                open.clear();
                text.push_str(&more);
                tell(&text, &open);
            }
            Streamed::NewMessage => text.clear(),
            Streamed::Result => result = Some(line.to_owned()),
            Streamed::Messages(messages) => {
                let before = open.last().map(|(id, _)| id.clone());
                for message in messages {
                    match message {
                        AgentMessage::ToolUse {
                            id,
                            name,
                            call,
                            parent: None,
                            ..
                        } => open.push((id, Activity { name, call })),
                        AgentMessage::ToolResult {
                            tool_use_id,
                            parent: None,
                            ..
                        } => open.retain(|(id, _)| *id != tool_use_id),
                        _ => {}
                    }
                }
                if before != open.last().map(|(id, _)| id.clone()) {
                    tell(&text, &open);
                }
            }
            Streamed::Other => {}
        }
    }
}

/// Skips the rest of a line too long to read.
async fn skip_line<R: AsyncBufRead + Unpin>(reader: &mut R) -> std::io::Result<()> {
    loop {
        let buf = reader.fill_buf().await?;
        if buf.is_empty() {
            return Ok(());
        }
        if let Some(end) = buf.iter().position(|&b| b == b'\n') {
            reader.consume(end + 1);
            return Ok(());
        }
        let len = buf.len();
        reader.consume(len);
    }
}

/// Variables a turn adds to its session's (`crate::claude_ai`).
pub(crate) type Env = Vec<(OsString, Option<OsString>)>;

/// Starts `claude` with `args` and `env` in `spec`'s sandbox and gives it
/// the prompt on stdin, so no shell sees it.
async fn spawn(
    executable: Option<PathBuf>,
    sandbox: Arc<dyn Sandbox>,
    spec: AgentSpec,
    args: Vec<OsString>,
    env: Env,
) -> Result<(crate::tree::Owned, ChildStdout, ChildStderr)> {
    let executable = detect::find(executable.as_deref(), &detect::Env::current())
        .map_err(|problem| ProtocolError::new(ErrorCode::Unavailable, problem.to_string()))?;
    detect::check_version(&executable)
        .await
        .map_err(|problem| ProtocolError::new(ErrorCode::Unavailable, problem.to_string()))?;
    let args = launch::with_walls(args, &spec.walled, &spec.hidden);
    let mut line = launch::line(&executable, args, &spec.cwd, spec.config_dir.as_deref());
    line.env.extend(env);
    let (line, report) =
        crate::contained(&*sandbox, &spec, &crate::launch::profile(&spec), line).map_err(failed)?;
    let wrapped = report.is_some() && cfg!(target_os = "linux");
    let child = launch::spawnable(&line)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| failed(format!("could not start {}: {e}", executable.display())))?;
    let mut child = crate::tree::Owned::new(child, wrapped);
    let (Some(mut stdin), Some(stdout), Some(stderr)) = child.pipes() else {
        return Err(failed("claude started without pipes"));
    };
    stdin
        .write_all(spec.prompt.as_bytes())
        .await
        .map_err(|e| failed(format!("could not ask claude: {e}")))?;
    drop(stdin);
    Ok((child, stdout, stderr))
}

/// What one line of `stream-json` means for the answer being written.
#[derive(Debug, PartialEq, Eq)]
enum Streamed {
    /// More text of the message being written.
    Text(String),
    /// A new message starts: the text so far was not the answer (it went
    /// on with a tool call).
    NewMessage,
    /// The result line, with the answer.
    Result,
    /// Whole messages: the tool calls it makes and their results.
    Messages(Vec<AgentMessage>),
    Other,
}

fn streamed(line: &str) -> Streamed {
    match crate::wire::parse(line) {
        crate::wire::Incoming::TextDelta(text) => return Streamed::Text(text),
        crate::wire::Incoming::TurnEnd { .. } => return Streamed::Result,
        crate::wire::Incoming::Messages(messages, _) => return Streamed::Messages(messages),
        _ => {}
    }
    let v: serde_json::Value = serde_json::from_str(line).unwrap_or_default();
    let starts = v.get("type").and_then(serde_json::Value::as_str) == Some("stream_event")
        && v.pointer("/event/type").and_then(serde_json::Value::as_str) == Some("message_start")
        && v.get("parent_tool_use_id")
            .is_none_or(serde_json::Value::is_null);
    if starts {
        Streamed::NewMessage
    } else {
        Streamed::Other
    }
}

/// [`lookup_args`] for an answer read as it is written: `stream-json` with
/// the text of each message as it streams.
pub(crate) fn streaming_lookup_args(level: Level) -> Vec<OsString> {
    let mut args = lookup_args(level);
    if let Some(format) = args.iter().position(|a| a == "json") {
        args[format] = OsString::from("stream-json");
        args.insert(format + 1, OsString::from("--verbose"));
        args.insert(format + 2, OsString::from("--include-partial-messages"));
    }
    args
}

/// The web tools a one-shot answer gets when its spec has the web (Home's,
/// ADR 0038 amendment 2026-12-11): as a research session's (ADR 0013), and
/// allowed ahead, since `-p` has no one to ask.
const WEB_TOOLS: &str = "WebSearch,WebFetch";

/// `args` of [`lookup_args`] with [`WEB_TOOLS`] too.
pub(crate) fn with_web(mut args: Vec<OsString>) -> Vec<OsString> {
    if let Some(tools) = args.iter().position(|a| a == "--tools") {
        args[tools + 1] = OsString::from(format!("{READ_TOOLS},{WEB_TOOLS}"));
    }
    args.extend(["--allowedTools", WEB_TOOLS].map(OsString::from));
    args
}

/// [`streaming_lookup_args`] in a conversation that is kept (ADR 0028):
/// without `--no-session-persistence`, going on with `resume` when set.
/// The tools stay the ones that read, unless it `acting`: then it gets
/// [`ACTING_TOOLS`] in Claude's own auto mode, which decides each call
/// (`docs/specs/coordinator-acts.md`).
pub(crate) fn kept_args(level: Level, resume: Option<&str>, acting: bool) -> Vec<OsString> {
    let mut args = streaming_lookup_args(level);
    args.retain(|a| a != "--no-session-persistence");
    if acting {
        if let Some(tools) = args.iter().position(|a| a == "--tools")
            && let Some(list) = args.get_mut(tools + 1)
        {
            *list = OsString::from(ACTING_TOOLS);
        }
        if let Some(mode) = args.iter().position(|a| a == "--permission-mode")
            && let Some(value) = args.get_mut(mode + 1)
        {
            *value = OsString::from("auto");
        }
    }
    if let Some(id) = resume {
        let at = args
            .iter()
            .position(|a| a == "--tools")
            .unwrap_or(args.len());
        args.splice(at..at, ["--resume", id].map(OsString::from));
    }
    args
}

/// The answer in `claude -p --output-format json`'s result, or why there
/// is none.
pub(crate) fn parse(out: &[u8], success: bool, stderr: &str) -> Result<String> {
    let result: Option<serde_json::Value> = serde_json::from_slice(out).ok();
    let text = result
        .as_ref()
        .and_then(|r| r.get("result"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim);
    let is_error = result
        .as_ref()
        .and_then(|r| r.get("is_error"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(true);
    match text {
        Some(text) if success && !is_error && !text.is_empty() => Ok(text.to_owned()),
        Some(text) if !text.is_empty() => {
            Err(failed(format!("the agent could not answer: {text}")))
        }
        _ => Err(failed(crate::join(
            "the agent could not answer".to_owned(),
            &crate::tail(stderr),
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_coordinator_s_conversation_is_kept_and_goes_on_reading_only() {
        let text = |args: Vec<OsString>| -> Vec<String> {
            args.into_iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect()
        };
        let new = text(kept_args(Level::default(), None, false));
        assert!(
            !new.iter()
                .any(|a| a == "--no-session-persistence" || a == "--resume")
        );
        assert_eq!(new[new.len() - 2..], ["--tools", "Read,Grep,Glob"]);
        let next = text(kept_args(Level::default(), Some("c1"), false));
        let at = next.iter().position(|a| a == "--resume");
        assert_eq!(
            at.and_then(|at| next.get(at + 1)).map(String::as_str),
            Some("c1")
        );
        assert!(!next.iter().any(|a| a == "--fork-session" || a == "--bare"));
        assert_eq!(next[next.len() - 2..], ["--tools", "Read,Grep,Glob"]);
        assert!(
            next.iter()
                .any(|a| a.contains(r#""crossSessionInbound":"refuse""#))
        );

        // The result line names the conversation and what the turn read.
        let result = r#"{"type":"result","subtype":"success","is_error":false,"result":"Hi","session_id":"c2","usage":{"input_tokens":4,"cache_read_input_tokens":20000,"cache_creation_input_tokens":6}}"#;
        let got = kept(result, "Hi".into());
        assert_eq!(got.conversation.as_deref(), Some("c2"));
        assert!(got.context_tokens >= 20_000, "{got:?}");
    }

    #[test]
    fn a_coordinator_turn_that_acts_gets_claude_code_s_tools_in_auto_mode() {
        let args: Vec<String> = kept_args(Level::default(), Some("c1"), true)
            .into_iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let after = |flag: &str| {
            let at = args.iter().position(|a| a == flag);
            at.and_then(|at| args.get(at + 1)).map(String::as_str)
        };
        assert_eq!(after("--tools"), Some(ACTING_TOOLS));
        assert_eq!(after("--permission-mode"), Some("auto"));
        assert_eq!(after("--resume"), Some("c1"));
        assert!(!ACTING_TOOLS.contains("AskUserQuestion"));
        for flag in [
            "--bare",
            "--permission-prompt-tool",
            "--dangerously-skip-permissions",
        ] {
            assert!(!args.iter().any(|a| a == flag), "{flag}");
        }
    }

    #[test]
    fn a_side_question_branches_with_read_tools_and_no_saved_session() {
        let plain: Vec<String> = args(Some("c1"), Level::default(), true)
            .into_iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let after = |flag: &str| {
            let at = plain.iter().position(|a| a == flag);
            at.and_then(|at| plain.get(at + 1)).map(String::as_str)
        };
        assert_eq!(after("--resume"), Some("c1"));
        assert_eq!(after("--setting-sources"), Some("user"));
        assert_eq!(after("--mcp-config"), Some(r#"{"mcpServers":{}}"#));
        assert_eq!(
            after("--settings"),
            Some(r#"{"crossSessionInbound":"refuse"}"#)
        );
        for flag in [
            "--fork-session",
            "--no-session-persistence",
            "--strict-mcp-config",
        ] {
            assert!(plain.iter().any(|a| a == flag), "{flag}");
        }
        assert_eq!(plain[plain.len() - 2..], ["--tools", "Read,Grep,Glob"]);
        assert!(
            !plain
                .iter()
                .any(|a| a == "--bare" || a == "--permission-prompt-tool")
        );
        assert!(!PROMPT.contains('\n'));
        let with_model = args(Some("c1"), haiku(), true);
        let held = args(Some("c1"), Level::default(), false);
        assert_eq!(held[held.len() - 2..], ["--tools", ""]);
        assert!(with_model.windows(2).any(|w| w[0] == "--model"));
    }

    fn haiku() -> Level {
        Level {
            model: Some(ovra_core::protocol::agents::AgentModel::Haiku),
            ..Level::default()
        }
    }

    #[test]
    fn a_question_on_its_own_starts_nothing_that_is_kept() {
        let once: Vec<String> = args(None, haiku(), true)
            .into_iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        for flag in [
            "--resume",
            "--fork-session",
            "--append-system-prompt",
            "--bare",
        ] {
            assert!(!once.iter().any(|a| a == flag), "{flag}");
        }
        assert!(once.iter().any(|a| a == "--no-session-persistence"));
        assert!(once.windows(2).any(|w| w == ["--model", "haiku"]));
        assert_eq!(once[once.len() - 2..], ["--tools", ""]);
    }

    #[test]
    fn the_coordinator_answer_only_reads_and_keeps_nothing() {
        let lookup: Vec<String> = lookup_args(Level::default())
            .into_iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        for flag in ["--resume", "--append-system-prompt", "--bare"] {
            assert!(!lookup.iter().any(|a| a == flag), "{flag}");
        }
        for flag in ["--no-session-persistence", "--strict-mcp-config"] {
            assert!(lookup.iter().any(|a| a == flag), "{flag}");
        }
        assert!(
            lookup
                .windows(2)
                .any(|w| w == ["--permission-mode", "default"])
        );
        assert_eq!(lookup[lookup.len() - 2..], ["--tools", "Read,Grep,Glob"]);
    }

    #[test]
    fn the_answer_is_the_result_text() {
        let ok = br#"{"type":"result","subtype":"success","is_error":false,"result":" It is on step 2.\n"}"#;
        assert_eq!(
            parse(ok, true, "").ok().as_deref(),
            Some("It is on step 2.")
        );
        let refused = br#"{"type":"result","is_error":true,"result":"No conversation found"}"#;
        let err = parse(refused, false, "").err().map(|e| e.message);
        assert_eq!(
            err.as_deref(),
            Some("the agent could not answer: No conversation found")
        );
        let err = parse(b"", false, "boom").err().map(|e| e.message);
        assert_eq!(err.as_deref(), Some("the agent could not answer: boom"));
    }

    #[test]
    fn an_answer_with_the_web_adds_and_allows_only_search_and_fetch() {
        let words = |args: Vec<OsString>| -> Vec<String> {
            args.into_iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect()
        };
        let plain = words(streaming_lookup_args(Level::default()));
        assert!(plain.ends_with(&["--tools".into(), "Read,Grep,Glob".into()]));
        assert!(!plain.iter().any(|a| a.contains("Web")));
        let web = words(with_web(streaming_lookup_args(Level::default())));
        assert!(web.ends_with(&[
            "--tools".into(),
            "Read,Grep,Glob,WebSearch,WebFetch".into(),
            "--allowedTools".into(),
            "WebSearch,WebFetch".into(),
        ]));
        assert_eq!(web.len(), plain.len() + 2);
    }

    #[test]
    fn a_streamed_answer_reads_its_text_as_it_comes_and_its_result_at_the_end() {
        let args: Vec<String> = streaming_lookup_args(Level::default())
            .into_iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(args.windows(4).any(|w| w
            == [
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages"
            ]));
        assert_eq!(args[args.len() - 2..], ["--tools", "Read,Grep,Glob"]);
        let delta = r#"{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"On "}}}"#;
        assert_eq!(streamed(delta), Streamed::Text("On ".into()));
        let start = r#"{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{}}}"#;
        assert_eq!(streamed(start), Streamed::NewMessage);
        let result =
            r#"{"type":"result","subtype":"success","is_error":false,"result":"On main."}"#;
        assert_eq!(streamed(result), Streamed::Result);
        assert_eq!(
            parse(result.as_bytes(), true, "").ok().as_deref(),
            Some("On main.")
        );
        assert_eq!(
            streamed(r#"{"type":"assistant","message":{"content":[]}}"#),
            Streamed::Messages(Vec::new())
        );
    }

    #[tokio::test]
    async fn a_streamed_turn_tells_the_call_it_runs_until_its_result_or_more_text() {
        let delta = |t: &str| {
            format!(
                r#"{{"type":"stream_event","parent_tool_use_id":null,"event":{{"type":"content_block_delta","index":0,"delta":{{"type":"text_delta","text":"{t}"}}}}}}"#
            )
        };
        let call = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"git log -3"}}]}}"#;
        let done = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"abc"}]}}"#;
        let result = r#"{"type":"result","subtype":"success","is_error":false,"result":"Done."}"#;
        let stream = format!(
            "{}\n{call}\n{done}\n{call}\n{}\n{result}\n",
            delta("Looking."),
            delta("Done.")
        );
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let into = seen.clone();
        let partial: Partial = Box::new(move |p: Progress<'_>| {
            let doing = p.doing.map(|a| a.name.clone());
            into.lock().expect("lock").push((p.text.to_owned(), doing));
        });
        let read = read_stream(stream.as_bytes(), &partial).await;
        assert_eq!(read.ok().flatten().as_deref(), Some(result));
        let bash = Some("Bash".to_owned());
        assert_eq!(
            *seen.lock().expect("lock"),
            [
                ("Looking.".to_owned(), None),
                ("Looking.".to_owned(), bash.clone()),
                ("Looking.".to_owned(), None),
                ("Looking.".to_owned(), bash),
                // The second call's result never came (a line too long to
                // read): writing again ends it.
                ("Looking.Done.".to_owned(), None),
            ]
        );
    }

    #[tokio::test]
    async fn a_streamed_turn_reads_past_a_megabyte_of_tool_output() {
        let tool = format!(
            "{{\"type\":\"user\",\"content\":\"{}\"}}\n",
            "x".repeat(600 << 10)
        );
        let huge = format!("{}\n", "y".repeat((MAX_LINE + 10) as usize));
        let delta = r#"{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Done."}}}"#;
        let result = r#"{"type":"result","subtype":"success","is_error":false,"result":"Done."}"#;
        let stream = format!("{tool}{tool}{huge}{delta}\n{result}\n");
        let seen = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let into = seen.clone();
        let partial: Partial =
            Box::new(move |p: Progress<'_>| *into.lock().expect("lock") = p.text.to_owned());
        let read = read_stream(stream.as_bytes(), &partial).await;
        assert_eq!(read.ok().flatten().as_deref(), Some(result));
        assert_eq!(*seen.lock().expect("lock"), "Done.");
    }
}
