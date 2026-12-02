//! Side questions (`docs/specs/side-questions.md`): one `claude -p` that
//! branches the running session's conversation (`--resume <id>
//! --fork-session`), keeps nothing on disk (`--no-session-persistence`),
//! gets no tools and answers once, in the session's own sandbox.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use ovra_core::protocol::levels::Level;
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{AgentSpec, Result, Sandbox};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::{detect, launch};

/// What the branch is told, after Claude Code's own system prompt. One
/// line, so it gets through `cmd.exe` when `claude` is a `.cmd` script.
const PROMPT: &str = include_str!("../../../agents/roles/aside.md").trim_ascii_end();

/// How long an answer may take before Ovra gives up on it.
const TIMEOUT: Duration = Duration::from_secs(180);

/// How much of the answer's output Ovra reads.
const MAX_OUTPUT: u64 = 1 << 20;

/// The arguments for a side question on conversation `id`. Like a
/// session's (`launch::args`), it never passes `--bare` and loads only the
/// user's own settings and no MCP server. `--tools ""` comes last: if a
/// shell drops the empty value, `claude` refuses the missing one instead
/// of starting with every tool.
/// Without `id`, the question starts a new conversation and carries its own
/// instructions (`ask_once`).
pub(crate) fn args(id: Option<&str>, level: Level) -> Vec<OsString> {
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
    args.extend(crate::launch::level_args(level));
    args.extend(["--tools", ""].map(OsString::from));
    args
}

fn failed(message: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::Internal, message)
}

/// Asks `spec.prompt` in a branch of `spec.resume`, or in a new
/// conversation without it, with `executable` or the `claude` found on the
/// system.
pub(crate) async fn answer(
    executable: Option<PathBuf>,
    sandbox: Arc<dyn Sandbox>,
    spec: AgentSpec,
) -> Result<String> {
    let args = args(spec.resume.as_deref(), spec.level);
    run(executable, sandbox, spec, args).await
}

/// The arguments for the Coordinator's answer to the person
/// (`docs/specs/coordinator-answers.md`): a new conversation that is not
/// kept, like [`args`] without `id`, with only the tools that read. The
/// prompt carries its own instructions. `-p` has no one to ask, so a call
/// Claude Code would ask about (a file outside the folder) is refused.
pub(crate) fn lookup_args(level: Level) -> Vec<OsString> {
    let mut args = args(None, level);
    let empty = args.pop();
    debug_assert_eq!(empty.as_deref(), Some(std::ffi::OsStr::new("")));
    args.push(OsString::from("Read,Grep,Glob"));
    args
}

/// Asks `spec.prompt` once with `args`, answering with the result text.
pub(crate) async fn run(
    executable: Option<PathBuf>,
    sandbox: Arc<dyn Sandbox>,
    spec: AgentSpec,
    args: Vec<OsString>,
) -> Result<String> {
    let executable = detect::find(executable.as_deref(), &detect::Env::current())
        .map_err(|problem| ProtocolError::new(ErrorCode::Unavailable, problem.to_string()))?;
    detect::check_version(&executable)
        .await
        .map_err(|problem| ProtocolError::new(ErrorCode::Unavailable, problem.to_string()))?;
    let line = launch::line(&executable, args, &spec.cwd, spec.config_dir.as_deref());
    let (line, _) = crate::contained(&*sandbox, &spec, line).map_err(failed)?;
    let run = async {
        let mut child = launch::spawnable(&line)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| failed(format!("could not start {}: {e}", executable.display())))?;
        let (Some(mut stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(failed("claude started without pipes"));
        };
        // The question goes on stdin, so no shell sees it.
        stdin
            .write_all(spec.prompt.as_bytes())
            .await
            .map_err(|e| failed(format!("could not ask claude: {e}")))?;
        drop(stdin);
        let (mut out, mut err) = (Vec::new(), String::new());
        let (mut stdout, mut stderr) = (stdout.take(MAX_OUTPUT), stderr.take(MAX_OUTPUT));
        let (read, _) = tokio::join!(
            stdout.read_to_end(&mut out),
            stderr.read_to_string(&mut err),
        );
        read.map_err(|e| failed(format!("could not read claude's answer: {e}")))?;
        if out.len() as u64 >= MAX_OUTPUT {
            // Dropping `child` kills it; it would block on a full pipe.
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
    fn a_side_question_branches_without_tools_or_a_saved_session() {
        let plain: Vec<String> = args(Some("c1"), Level::default())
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
        for flag in [
            "--fork-session",
            "--no-session-persistence",
            "--strict-mcp-config",
        ] {
            assert!(plain.iter().any(|a| a == flag), "{flag}");
        }
        assert_eq!(plain[plain.len() - 2..], ["--tools", ""]);
        assert!(
            !plain
                .iter()
                .any(|a| a == "--bare" || a == "--permission-prompt-tool")
        );
        assert!(!PROMPT.contains('\n'));
        let with_model = args(Some("c1"), haiku());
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
        let once: Vec<String> = args(None, haiku())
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
}
