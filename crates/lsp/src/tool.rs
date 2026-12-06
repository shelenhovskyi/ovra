//! One run of a formatter or linter (`docs/specs/extensions.md`, level 2):
//! a bare program from the absolute entries of `PATH`, through the sandbox
//! with a server's profile that hides the project's secrets (unsandboxed,
//! with nothing hidden, only where the core allowed it), the file's text on
//! stdin, its stdout up to a cap, cut off at a timeout.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{
    CommandLine, MAX_TOOL_OUTPUT, ProfileNetwork, Result, Sandbox, SandboxStatus, ServerProfile,
    ToolOutput, ToolRun,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

use crate::group::{self, Group};
use crate::known;

/// The command line of `run`, with `path` as `PATH`: through the sandbox
/// when there is one, else unsandboxed only when `run.unsandboxed`, with
/// `outer` (Ovra's environment) cut down as for an unsandboxed server.
/// Nothing but a bare name found on `PATH`. Looks through the project for
/// secrets when sandboxed: call it off the async threads.
pub(crate) fn line(
    sandbox: &dyn Sandbox,
    caches: &Path,
    run: &ToolRun,
    path: Option<&OsStr>,
    outer: impl IntoIterator<Item = OsString>,
) -> Result<CommandLine> {
    let sandboxed = matches!(sandbox.status(), SandboxStatus::Available { .. });
    if !sandboxed && !run.unsandboxed {
        return Err(ProtocolError::new(
            ErrorCode::Unavailable,
            format!(
                "{} runs only with the sandbox or with Run without the sandbox on",
                run.program
            ),
        ));
    }
    let bare = Path::new(&run.program);
    if bare.is_absolute() || bare.components().count() != 1 {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "a formatter or linter is a bare program name",
        ));
    }
    let program = known::find(bare, path).ok_or_else(|| {
        ProtocolError::new(
            ErrorCode::NotFound,
            format!("{} is not installed", run.program),
        )
    })?;
    let (program, script) = known::direct(program, path, cfg!(windows)).ok_or_else(|| {
        ProtocolError::new(
            ErrorCode::BadRequest,
            format!("{} is a batch file, which Ovra does not run", run.program),
        )
    })?;
    let cache = crate::cache_dir(caches, &run.project, &run.cache)?;
    let set = |key: &str, value: OsString| (OsString::from(key), Some(value));
    let line = CommandLine {
        program,
        args: script
            .map(OsString::from)
            .into_iter()
            .chain(run.args.iter().map(OsString::from))
            .collect(),
        env: vec![
            set("XDG_CACHE_HOME", cache.join("cache").into()),
            set("TMPDIR", cache.join("tmp").into()),
        ],
        cwd: run.root.clone(),
    };
    if !sandboxed {
        // Built here, not through `Sandbox::wrap_server`, which refuses a
        // profile with files to hide: without a sandbox nothing can hide
        // the project's secrets, and the person allowed this run knowing
        // its program can read them.
        return Ok(crate::env::unsandboxed(line, outer, cfg!(windows)));
    }
    let profile = ServerProfile {
        project: run.root.clone(),
        cache_dir: cache,
        read: Vec::new(),
        hide: crate::secrets::in_project(&run.root)?,
        network: ProfileNetwork::Blocked,
    };
    sandbox.wrap_server(&profile, line).map_err(|e| {
        ProtocolError::new(
            e.code,
            format!("the sandbox cannot run {}: {}", run.program, e.message),
        )
    })
}

/// Runs `line` with `input` on stdin: its stdout up to the cap, killed at
/// `timeout`. Must run inside a tokio runtime.
pub(crate) async fn output(
    line: &CommandLine,
    input: String,
    timeout: Duration,
    name: &str,
) -> Result<ToolOutput> {
    let mut command = Command::new(&line.program);
    command.args(&line.args).current_dir(&line.cwd);
    for (key, value) in ovra_core::child_path::env(&line.env) {
        match value {
            Some(value) => command.env(key, value),
            None => command.env_remove(key),
        };
    }
    group::own(&mut command);
    let mut child = Group(
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| {
                ProtocolError::new(
                    ErrorCode::Unavailable,
                    format!("could not start {name}: {e}"),
                )
            })?,
    );
    let (Some(mut stdin), Some(stdout)) = (child.0.stdin.take(), child.0.stdout.take()) else {
        return Err(ProtocolError::new(
            ErrorCode::Internal,
            format!("{name} started without pipes"),
        ));
    };
    // A tool that stops reading early is fine: what it wrote counts.
    tokio::spawn(async move {
        let _ = stdin.write_all(input.as_bytes()).await;
    });
    let run = async {
        let (stdout, cut) = capped(stdout, MAX_TOOL_OUTPUT).await?;
        if cut {
            child.kill();
        }
        let status = child.0.wait().await?;
        Ok::<_, std::io::Error>(ToolOutput {
            stdout,
            cut,
            success: status.success(),
        })
    };
    match tokio::time::timeout(timeout, run).await {
        Ok(Ok(out)) => Ok(out),
        Ok(Err(e)) => Err(ProtocolError::new(
            ErrorCode::Unavailable,
            format!("{name} failed: {e}"),
        )),
        // Dropping the child kills it and what it started.
        Err(_) => Err(ProtocolError::new(
            ErrorCode::Unavailable,
            format!("{name} was cut off after {} ms", timeout.as_millis()),
        )),
    }
}

/// At most `cap` bytes of `reader`, and whether it held more.
async fn capped(reader: impl AsyncRead + Unpin, cap: usize) -> std::io::Result<(Vec<u8>, bool)> {
    let mut out = Vec::new();
    let limit = u64::try_from(cap).unwrap_or(u64::MAX).saturating_add(1);
    reader.take(limit).read_to_end(&mut out).await?;
    let cut = out.len() > cap;
    out.truncate(cap);
    Ok((out, cut))
}

#[cfg(test)]
mod tests;
