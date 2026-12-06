//! Claude cloud sessions for parts (ADR 0035, `docs/specs/cloud-parts.md`):
//! the person's own `claude --cloud` starts one for the GitHub remote and
//! branch of the part's copy, and `claude -p --cloud <id>` queues messages
//! into it. Neither runs an agent here: the session works on Anthropic's
//! machines, so no sandbox wraps these calls. Nothing reads or passes on a
//! credential; `claude` signs in through its own files as always.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{CloudSend, CloudSession, CloudStart, Result};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::{detect, launch};

/// How long `claude --cloud` may take to make the session (it may upload
/// nothing, but it asks claude.ai and GitHub).
const TIMEOUT: Duration = Duration::from_secs(120);
/// How much of its output Ovra reads.
const MAX_OUTPUT: u64 = 64 << 10;
/// The page a session's id is read from.
const PAGE: &str = "https://claude.ai/code/";

fn failed(message: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::Unavailable, message)
}

/// `session_…` or `cse_…` of letters and digits: what the CLI prints and
/// takes, and nothing that could read as an option.
pub(crate) fn valid_id(id: &str) -> bool {
    let rest = id
        .strip_prefix("session_")
        .or_else(|| id.strip_prefix("cse_"));
    rest.is_some_and(|r| {
        !r.is_empty() && r.len() <= 100 && r.bytes().all(|b| b.is_ascii_alphanumeric())
    })
}

/// The arguments that make a session for `prompt`. A prompt that starts
/// with `-` would read as an option, so it gets a word in front.
pub(crate) fn start_args(prompt: &str) -> Vec<OsString> {
    let prompt = if prompt.starts_with('-') {
        format!("Task: {prompt}")
    } else {
        prompt.to_owned()
    };
    vec!["--cloud".into(), prompt.into()]
}

/// The arguments that queue a message into session `id`; the message
/// goes on stdin, so it is never read as an option.
pub(crate) fn send_args(id: &str) -> Vec<OsString> {
    ["-p", "--cloud", id, "--output-format", "json"]
        .map(OsString::from)
        .to_vec()
}

/// The session in what `claude --cloud` printed: its `View:` line names
/// its page (`https://claude.ai/code/session_…?from=cli`).
pub(crate) fn parse_started(out: &str) -> Option<CloudSession> {
    out.lines().find_map(|line| {
        let url = line.trim().strip_prefix("View:")?.trim();
        let rest = url.strip_prefix(PAGE)?;
        let id = rest.split(['?', '#', '/']).next()?;
        valid_id(id).then(|| CloudSession {
            id: id.to_owned(),
            url: format!("{PAGE}{id}"),
        })
    })
}

/// Whether `claude -p --cloud` said the message went in, else why not.
pub(crate) fn parse_sent(out: &str) -> std::result::Result<(), String> {
    let line = out.lines().rev().find(|l| l.trim_start().starts_with('{'));
    let value: serde_json::Value =
        serde_json::from_str(line.unwrap_or_default()).map_err(|_| "no answer".to_owned())?;
    if value.get("ok") == Some(&serde_json::Value::Bool(true)) {
        return Ok(());
    }
    let error = value.get("error").and_then(serde_json::Value::as_str);
    Err(error
        .unwrap_or("it was refused")
        .chars()
        .take(300)
        .collect())
}

/// Runs `claude` with `args` in `cwd`, `stdin` on its input; its output
/// and whether it exited well.
async fn run(
    executable: Option<&Path>,
    config_dir: Option<&Path>,
    cwd: &Path,
    args: Vec<OsString>,
    stdin: Option<&str>,
) -> Result<(String, String, bool)> {
    let executable = detect::find(executable, &detect::Env::current())
        .map_err(|problem| failed(problem.to_string()))?;
    let line = launch::line(&executable, args, cwd, config_dir);
    let mut child = launch::spawnable(&line)
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| failed(format!("could not start {}: {e}", executable.display())))?;
    if let (Some(text), Some(mut input)) = (stdin, child.stdin.take()) {
        input
            .write_all(text.as_bytes())
            .await
            .map_err(|e| failed(format!("could not write to claude: {e}")))?;
    }
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(failed("claude started without pipes"));
    };
    let ran = async {
        let (mut out, mut err) = (String::new(), String::new());
        let (mut stdout, mut stderr) = (stdout.take(MAX_OUTPUT), stderr.take(MAX_OUTPUT));
        let _ = tokio::join!(
            stdout.read_to_string(&mut out),
            stderr.read_to_string(&mut err)
        );
        let exit = child.wait().await;
        (out, err, exit.is_ok_and(|e| e.success()))
    };
    tokio::time::timeout(TIMEOUT, ran)
        .await
        .map_err(|_| failed("claude --cloud took too long"))
}

/// The last line of `err`, for a refusal the person reads.
fn why(err: &str) -> String {
    let line = err.lines().rev().find(|l| !l.trim().is_empty());
    line.unwrap_or("it gave no reason")
        .trim()
        .chars()
        .take(300)
        .collect()
}

pub(crate) async fn start(fallback: Option<PathBuf>, start: CloudStart) -> Result<CloudSession> {
    let executable = start.executable.or(fallback);
    let args = start_args(&start.prompt);
    let (out, err, _) = run(
        executable.as_deref(),
        start.config_dir.as_deref(),
        &start.cwd,
        args,
        None,
    )
    .await?;
    parse_started(&out).ok_or_else(|| {
        failed(format!(
            "claude --cloud started no session: {}",
            why(if err.trim().is_empty() { &out } else { &err })
        ))
    })
}

pub(crate) async fn send(fallback: Option<PathBuf>, send: CloudSend) -> Result<()> {
    if !valid_id(&send.id) {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "not a cloud session's id",
        ));
    }
    let executable = send.executable.or(fallback);
    // Never the part's copy: files the cloud pushed land there, and their
    // project settings must not run here. A fresh empty folder has none.
    let empty =
        tempfile::tempdir().map_err(|e| failed(format!("no folder to run claude in: {e}")))?;
    let (out, err, _) = run(
        executable.as_deref(),
        send.config_dir.as_deref(),
        empty.path(),
        send_args(&send.id),
        Some(&send.text),
    )
    .await?;
    parse_sent(&out).map_err(|e| {
        failed(format!(
            "the cloud session did not take the message: {}",
            if err.trim().is_empty() { e } else { why(&err) }
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_session_is_read_from_its_view_line() {
        // As Claude Code 2.1.337 printed it on the owner's Mac.
        let out = "Created cloud session: Ovra cloud check spike\n\
                   View: https://claude.ai/code/session_01UBJnnuE6goUk8skhusXNfM?from=cli&m=0\n\
                   Resume with: claude --teleport session_01UBJnnuE6goUk8skhusXNfM\n";
        assert_eq!(
            parse_started(out),
            Some(CloudSession {
                id: "session_01UBJnnuE6goUk8skhusXNfM".into(),
                url: "https://claude.ai/code/session_01UBJnnuE6goUk8skhusXNfM".into(),
            })
        );
        for odd in [
            "View: https://evil.example/code/session_1",
            "View: https://claude.ai/code/session_1;rm",
            "View: https://claude.ai/code/--help",
            "Created cloud session: x",
        ] {
            assert_eq!(parse_started(odd), None, "{odd}");
        }
    }

    #[test]
    fn a_message_is_sent_on_stdin_to_a_checked_id() {
        assert!(valid_id("session_01ab") && valid_id("cse_9"));
        for odd in ["session_", "-p", "session_a b", "x_1", "session_a/b"] {
            assert!(!valid_id(odd), "{odd}");
        }
        assert_eq!(
            send_args("session_1"),
            ["-p", "--cloud", "session_1", "--output-format", "json"].map(OsString::from)
        );
        assert_eq!(
            parse_sent(r#"{"ok":true,"session_id":"session_1","url":"u"}"#),
            Ok(())
        );
        assert_eq!(
            parse_sent(r#"{"ok":false,"session_id":"session_1","error":"archived"}"#),
            Err("archived".into())
        );
        assert!(parse_sent("Error: no").is_err());
    }

    #[test]
    fn a_prompt_never_reads_as_an_option() {
        assert_eq!(
            start_args("Fix it"),
            ["--cloud", "Fix it"].map(OsString::from)
        );
        assert_eq!(
            start_args("--help"),
            ["--cloud", "Task: --help"].map(OsString::from)
        );
    }
}
