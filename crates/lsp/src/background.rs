//! One run of an extension's background command
//! (`docs/specs/extensions.md`, "Background extensions"): its interpreter,
//! a bare name from the absolute entries of `PATH`, with its entry file;
//! the events on stdin; output ignored; cut off at a timeout. Through the
//! sandbox with its own profile where one can hold it, unsandboxed only
//! where the core allowed it. Either way the environment is cleared to a
//! fixed list.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use ovra_core::path::RelPath;
use ovra_core::protected::{AGENT_STATE_IN_HOME, KEYS_IN_HOME};
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{
    BackgroundJob, CommandLine, ExtProfile, ProfileNetwork, Result, Sandbox,
};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::group::{self, Group};
use crate::known;

/// Install prefixes taken whole when the interpreter is in them: their
/// libraries sit beside its own folder.
const PREFIXES: [&str; 2] = ["/opt/homebrew", "/usr/local"];

/// The names an unsandboxed run keeps from Ovra's environment besides
/// those it sets; on Windows a process needs the rest to start at all.
const KEPT: [&str; 1] = ["LANG"];
const WINDOWS_KEPT: [&str; 4] = ["SystemRoot", "SystemDrive", "windir", "PATHEXT"];

/// The command line of `job`, with `path` as `PATH` and `home` as the
/// person's home folder: through the sandbox when it can hold the run,
/// else unsandboxed only when `job.unsandboxed`, with every name of
/// `outer` (Ovra's environment) removed but those kept. Makes the run's
/// data folder. Call it off the async threads.
pub(crate) fn line(
    sandbox: &dyn Sandbox,
    job: &BackgroundJob,
    path: Option<&OsStr>,
    home: &Path,
    outer: impl IntoIterator<Item = OsString>,
) -> Result<CommandLine> {
    let sandboxed = sandbox.wraps_ext();
    if !sandboxed && !job.unsandboxed {
        return Err(ProtocolError::new(
            ErrorCode::Unavailable,
            format!(
                "{} runs only with the sandbox or with Run without the sandbox on",
                job.ext
            ),
        ));
    }
    let bare = Path::new(&job.interpreter);
    if bare.is_absolute() || bare.components().count() != 1 {
        return Err(bad("an interpreter is a bare program name"));
    }
    let found = known::find(bare, path).ok_or_else(|| {
        ProtocolError::new(
            ErrorCode::NotFound,
            format!("{} is not installed", job.interpreter),
        )
    })?;
    let (program, script) = known::direct(found, path, cfg!(windows))
        .ok_or_else(|| bad(format!("{} is a batch file", job.interpreter)))?;
    let entry = RelPath::parse(&job.entry)?.under(&job.folder);
    if job.data_dir.starts_with(&job.folder) {
        return Err(bad("an extension's data folder is outside its folder"));
    }
    let tmp = job.data_dir.join("tmp");
    std::fs::create_dir_all(&tmp).map_err(|e| {
        ProtocolError::new(
            ErrorCode::Internal,
            format!("could not create {}: {e}", tmp.display()),
        )
    })?;
    let set = |key: &str, value: &Path| (OsString::from(key), Some(value.as_os_str().to_owned()));
    let mut env = vec![set("HOME", &job.data_dir), set("TMPDIR", &tmp)];
    if cfg!(windows) {
        env.extend([set("TEMP", &tmp), set("TMP", &tmp)]);
    }
    let line = CommandLine {
        args: script
            .map(OsString::from)
            .into_iter()
            .chain([entry.into_os_string()])
            .collect(),
        program: program.clone(),
        env,
        cwd: job.data_dir.clone(),
    };
    if !sandboxed {
        return Ok(cleared(line, path, outer, cfg!(windows)));
    }
    let profile = ExtProfile {
        folder: job.folder.clone(),
        read: vec![install_folder(&program, home, &job.avoid)?],
        data_dir: job.data_dir.clone(),
        hide: job.avoid.clone(),
        network: match &job.proxy {
            Some(proxy) => ProfileNetwork::Proxy {
                address: proxy.address.clone(),
                ca_bundle: None,
                variables: Vec::new(),
            },
            None => ProfileNetwork::Blocked,
        },
    };
    sandbox.wrap_ext(&profile, line).map_err(|e| {
        ProtocolError::new(
            e.code,
            format!("the sandbox cannot run {}: {}", job.ext, e.message),
        )
    })
}

fn bad(message: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, message)
}

/// The interpreter's install folder: the folder above the `bin` folder
/// that holds the real binary, or that binary's own folder; all of
/// [`PREFIXES`] when it is in one. Refused when it is `/`, holds the home
/// folder, meets a folder of `avoid` (projects, Ovra's data) or holds a
/// path of keys or an agent's state.
fn install_folder(program: &Path, home: &Path, avoid: &[PathBuf]) -> Result<PathBuf> {
    let real =
        std::fs::canonicalize(program).map_err(|e| bad(format!("{}: {e}", program.display())))?;
    let dir = real.parent().unwrap_or(Path::new("/"));
    let mut folder = if dir.ends_with("bin") {
        dir.parent().unwrap_or(dir)
    } else {
        dir
    }
    .to_path_buf();
    if let Some(prefix) = PREFIXES
        .iter()
        .map(Path::new)
        .find(|p| folder.starts_with(p))
    {
        folder = prefix.to_path_buf();
    }
    let refuse = |why: &str| {
        Err(bad(format!(
            "the interpreter's folder {} {why}",
            folder.display()
        )))
    };
    // The program's path is real, so the folders it is held against are made
    // real too (macOS's /var is /private/var, Windows adds \\?\).
    let made_real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let home = &made_real(home);
    let avoid: Vec<PathBuf> = avoid.iter().map(|a| made_real(a)).collect();
    let meets = |a: &Path, b: &Path| a.starts_with(b) || b.starts_with(a);
    if folder.parent().is_none() || home.starts_with(&folder) {
        return refuse("holds the home folder");
    }
    if avoid.iter().any(|a| meets(&folder, a)) {
        return refuse("is a project's or Ovra's");
    }
    let secret = KEYS_IN_HOME.iter().chain(&AGENT_STATE_IN_HOME);
    if secret
        .map(|name| home.join(name))
        .any(|s| meets(&folder, &s))
    {
        return refuse("holds keys or an agent's settings");
    }
    Ok(folder)
}

/// `line` without a sandbox: every name of `outer` removed but [`KEPT`],
/// `PATH` cut to its absolute entries, then the line's own.
fn cleared(
    line: CommandLine,
    path: Option<&OsStr>,
    outer: impl IntoIterator<Item = OsString>,
    windows: bool,
) -> CommandLine {
    let kept = |name: &OsStr| {
        name.to_str().is_some_and(|name| {
            KEPT.contains(&name)
                || (windows && WINDOWS_KEPT.iter().any(|k| k.eq_ignore_ascii_case(name)))
        })
    };
    let mut env: Vec<(OsString, Option<OsString>)> = outer
        .into_iter()
        .filter(|name| !kept(name))
        .map(|name| (name, None))
        .collect();
    let entries = path.map(|p| {
        std::env::split_paths(p)
            .filter(|e| e.is_absolute())
            .collect::<Vec<_>>()
    });
    let path = std::env::join_paths(entries.unwrap_or_default()).unwrap_or_default();
    env.push(("PATH".into(), Some(path)));
    env.extend(line.env);
    CommandLine { env, ..line }
}

/// Runs `line` with `input` on stdin, its output dropped, killed with
/// what it started at `timeout` or when dropped. Must run inside a tokio
/// runtime.
pub(crate) async fn run(line: &CommandLine, input: Vec<u8>, timeout: Duration) -> Result<()> {
    let mut command = Command::new(&line.program);
    command.args(&line.args).current_dir(&line.cwd);
    for (key, value) in &line.env {
        match value {
            Some(value) => command.env(key, value),
            None => command.env_remove(key),
        };
    }
    let failed = |why: String| ProtocolError::new(ErrorCode::Unavailable, why);
    group::own(&mut command);
    let mut child = Group(
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| failed(format!("it did not start: {e}")))?,
    );
    if let Some(mut stdin) = child.0.stdin.take() {
        // One that stops reading early is fine.
        tokio::spawn(async move {
            let _ = stdin.write_all(&input).await;
        });
    }
    match tokio::time::timeout(timeout, child.0.wait()).await {
        Ok(Ok(status)) if status.success() => Ok(()),
        Ok(Ok(status)) => Err(failed(match status.code() {
            Some(code) => format!("it exited with code {code}"),
            None => "it was stopped by a signal".into(),
        })),
        Ok(Err(e)) => Err(failed(format!("it failed: {e}"))),
        // Dropping the child kills it and what it started.
        Err(_) => Err(failed(format!(
            "it was cut off after {} s",
            timeout.as_secs()
        ))),
    }
}

#[cfg(test)]
mod tests;
