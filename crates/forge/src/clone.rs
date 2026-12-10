//! `git clone` of a repository into a new folder (`projects.clone`), with
//! the person's own git and sign-in. Security code: the address is checked
//! by `parse::clone_url` and git is told to allow only https and ssh, so
//! neither the address nor a submodule or `insteadOf` rewrite can reach
//! `file://` or `ext::`. No hook runs (not even the person's own template
//! or global ones), no submodule is fetched and no file monitor starts.
//! Only git's own progress lines are read for progress; what the server
//! prints (`remote: ...`) is never shown as progress. ssh runs in batch
//! mode: a host key or passphrase prompt fails at once instead of waiting
//! on the terminal the daemon was started from.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use ovra_services::protocol::projects::CloneStage;
use ovra_services::protocol::{ErrorCode, ProtocolError};
use ovra_services::{CloneCancel, Result};
use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};

use crate::parse::{self, scrub};
use crate::run::{GH_TIMEOUT, QUIET, run};

/// The longest a clone may take; Cancel stops it before that.
const CLONE_TIMEOUT: Duration = Duration::from_secs(60 * 60);
/// How much of what git wrote, besides progress, is kept for an error.
const TAIL: usize = 4096;

/// The `-c` settings every clone runs with.
fn settings() -> [String; 6] {
    [
        crate::no_hooks().to_owned(),
        "core.fsmonitor=false".to_owned(),
        "submodule.recurse=false".to_owned(),
        "protocol.allow=never".to_owned(),
        "protocol.https.allow=always".to_owned(),
        "protocol.ssh.allow=always".to_owned(),
    ]
}

/// Clones `url` into `dest`, which it makes; reports progress through
/// `progress`. On failure, cancel or timeout it ends git and removes
/// `dest`.
pub(crate) async fn clone_repo(
    git: &Path,
    url: &str,
    dest: &Path,
    mut progress: impl FnMut(CloneStage, u8) + Send,
    cancel: &CloneCancel,
) -> Result<()> {
    let host = parse::clone_url(url)?;
    let parent = dest.parent().ok_or_else(|| {
        ProtocolError::new(ErrorCode::BadRequest, "the clone needs a folder to go in")
    })?;
    std::fs::create_dir(dest).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => ProtocolError::new(
            ErrorCode::Conflict,
            "A folder with that name is already there.",
        ),
        std::io::ErrorKind::NotFound => {
            ProtocolError::new(ErrorCode::NotFound, "The folder to put it in is not there.")
        }
        _ => ProtocolError::new(
            ErrorCode::Internal,
            format!("could not make the folder: {e}"),
        ),
    })?;
    // Removes the folder unless the clone went through, also when this
    // call is dropped.
    let mut made = Made(Some(dest.to_owned()));
    progress(CloneStage::Connecting, 0);
    let env = std::env::var("GIT_SSH_COMMAND").ok();
    let git_ssh = std::env::var_os("GIT_SSH").is_some();
    let ssh = ssh_command(git, dest, env.as_deref(), git_ssh).await;
    let mut command = Command::new(git);
    #[cfg(unix)]
    command.process_group(0);
    for setting in settings() {
        command.arg("-c").arg(setting);
    }
    command
        .args(["clone", "--progress", "--no-recurse-submodules", "--", url])
        .arg(dest)
        .env(
            "PATH",
            ovra_services::child_path::absolute(std::env::var_os("PATH")),
        )
        .envs(QUIET)
        // Wins over the person's environment and config alike.
        .env("GIT_ALLOW_PROTOCOL", "https:ssh")
        .current_dir(parent)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(ssh) = ssh {
        command.env("GIT_SSH_COMMAND", ssh);
    }
    let mut running = Running(Some(command.spawn().map_err(|e| {
        ProtocolError::new(ErrorCode::Unavailable, format!("could not run git: {e}"))
    })?));
    let mut stderr = running.child().stderr.take();
    let mut lines = Lines::default();
    let deadline = tokio::time::sleep(CLONE_TIMEOUT);
    tokio::pin!(deadline);
    let mut buf = [0u8; 4096];
    let stopped = loop {
        let Some(pipe) = stderr.as_mut() else {
            break None;
        };
        tokio::select! {
            read = pipe.read(&mut buf) => match read {
                Ok(0) | Err(_) => break None,
                Ok(n) => lines.feed(&buf[..n], &mut progress),
            },
            () = cancel.cancelled() => break Some(None),
            () = &mut deadline => break Some(Some(CLONE_TIMEOUT)),
        }
    };
    if let Some(timed_out) = stopped {
        running.end().await;
        made.remove().await;
        return Err(match timed_out {
            Some(limit) => ProtocolError::new(
                ErrorCode::Unavailable,
                format!(
                    "git clone did not finish within {} min",
                    limit.as_secs() / 60
                ),
            ),
            None => ProtocolError::new(ErrorCode::Conflict, "the clone was cancelled"),
        });
    }
    let status = tokio::select! {
        status = running.child().wait() => status,
        () = cancel.cancelled() => {
            running.end().await;
            made.remove().await;
            return Err(ProtocolError::new(ErrorCode::Conflict, "the clone was cancelled"));
        }
    };
    running.0 = None;
    match status {
        Ok(status) if status.success() => {
            made.0 = None;
            Ok(())
        }
        Ok(_) => {
            made.remove().await;
            Err(explain(&host, &lines.tail))
        }
        Err(e) => {
            made.remove().await;
            Err(ProtocolError::new(
                ErrorCode::Internal,
                format!("could not run git: {e}"),
            ))
        }
    }
}

/// The `GIT_SSH_COMMAND` for a clone into `dest`: the ssh command git
/// would use (`env`, then `core.sshCommand`, then `GIT_SSH`, then `ssh`)
/// in batch mode. `None` keeps git's own choice whenever Ovra cannot know
/// it: config with conditional includes (they resolve only inside the new
/// repository), or a read that failed. Config is read without any
/// repository's own (`dest/.git` is not there yet), as `git clone` does.
pub(crate) async fn ssh_command(
    git: &Path,
    dest: &Path,
    env: Option<&str>,
    git_ssh: bool,
) -> Option<String> {
    if set(env).is_some() {
        return batch_ssh(env, None, git_ssh);
    }
    let no_repo = dest.join(".git");
    let no_repo = no_repo.to_str()?;
    let read = |what: &'static [&'static str]| {
        let args = [&["--git-dir", no_repo, "config"][..], what].concat();
        async move {
            run(git, dest, "git config", &args, None, GH_TIMEOUT)
                .await
                .ok()
        }
    };
    // Exit code 1 is "none"; anything else is not known.
    match read(&["--get-regexp", "^includeif\\."]).await?.code {
        Some(1) => {}
        _ => return None,
    }
    let config = read(&["--get", "core.sshCommand"]).await?;
    let config = match config.code {
        Some(0) => Some(config.stdout),
        Some(1) => None,
        _ => return None,
    };
    batch_ssh(None, config.as_deref(), git_ssh)
}

/// `command` (from the environment, else from `config`, else `ssh`) told
/// never to ask; `None` leaves git's own choice: a `GIT_SSH` program, or a
/// command that is not OpenSSH and may not take `-o`.
pub(crate) fn batch_ssh(env: Option<&str>, config: Option<&str>, git_ssh: bool) -> Option<String> {
    let command = match set(env).or(set(config)) {
        Some(command) => command,
        None if git_ssh => return None,
        None => "ssh",
    };
    let program = command.split_whitespace().next()?.trim_matches(['"', '\'']);
    let name = Path::new(program).file_stem()?.to_string_lossy();
    name.eq_ignore_ascii_case("ssh")
        .then(|| format!("{command} -o BatchMode=yes"))
}

/// `command` without its ends, `None` when nothing is left.
fn set(command: Option<&str>) -> Option<&str> {
    command.map(str::trim).filter(|c| !c.is_empty())
}

/// A plain message for what git said when a clone failed; the end of it,
/// without the user part of any URL, when it is none of the usual cases.
pub(crate) fn explain(host: &str, said: &str) -> ProtocolError {
    let said = scrub(said);
    let has = |text: &str| said.contains(text);
    let missing = said.lines().any(|l| {
        l.contains("Repository not found")
            || (l.starts_with("fatal: repository '") && l.ends_with("' not found"))
            || l.contains("does not appear to be a git repository")
    });
    let (code, text) = if missing {
        (
            ErrorCode::NotFound,
            "No repository at that address, or your account cannot see it.".to_owned(),
        )
    } else if has("Host key verification failed") {
        (
            ErrorCode::Unavailable,
            format!(
                "ssh does not know {host} yet. Connect to it once in a terminal to accept its key, then try again."
            ),
        )
    } else if has("could not read Username")
        || has("could not read Password")
        || has("Authentication failed")
        || has("terminal prompts disabled")
        || has("Permission denied (publickey")
    {
        (
            ErrorCode::Unavailable,
            format!(
                "git could not sign in to {host}. Sign in once with git in a terminal (for GitHub: gh auth login), then try again."
            ),
        )
    } else if has("Could not resolve host") || has("Could not resolve hostname") {
        (
            ErrorCode::Unavailable,
            format!("Could not reach {host}. Check the address and the connection."),
        )
    } else if has("not allowed") && has("transport") {
        (
            ErrorCode::BadRequest,
            "Ovra clones only over https and ssh.".to_owned(),
        )
    } else {
        let text = said.trim();
        let mut start = text.len().saturating_sub(1000);
        while !text.is_char_boundary(start) {
            start += 1;
        }
        (
            ErrorCode::Internal,
            format!("git clone failed: {}", &text[start..]),
        )
    };
    ProtocolError::new(code, text)
}

/// The folder a clone made; removed when dropped unless taken out.
struct Made(Option<PathBuf>);

impl Made {
    /// Removes the folder off the async threads, trying again for about a
    /// second while a just-killed git may still write a last file.
    async fn remove(&mut self) {
        let Some(dir) = self.0.take() else { return };
        for wait in [0, 10, 20, 50, 100, 200, 300, 400] {
            tokio::time::sleep(Duration::from_millis(wait)).await;
            let at = dir.clone();
            let gone = tokio::task::spawn_blocking(move || remove(&at))
                .await
                .unwrap_or(false);
            if gone {
                return;
            }
        }
    }
}

impl Drop for Made {
    /// A dropped call: removed in the background where a runtime is.
    fn drop(&mut self) {
        let Some(dir) = self.0.take() else { return };
        match tokio::runtime::Handle::try_current() {
            Ok(runtime) => {
                runtime.spawn(async move { Made(Some(dir)).remove().await });
            }
            Err(_) => {
                remove(&dir);
            }
        }
    }
}

/// Removes `dir` and what is in it, never following a link; whether it
/// is gone.
fn remove(dir: &Path) -> bool {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => true,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

/// The running git; killed with its process group (ssh, a credential
/// helper) when dropped before it was waited for.
struct Running(Option<Child>);

impl Running {
    fn child(&mut self) -> &mut Child {
        // Taken only by `end` and after `wait`, which come last.
        self.0
            .as_mut()
            .unwrap_or_else(|| unreachable!("git was already ended"))
    }

    /// Kills git and what it started, and waits until git is gone.
    async fn end(&mut self) {
        if let Some(mut child) = self.0.take() {
            kill_group(&child);
            let _ = child.kill().await;
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // Then `kill_on_drop` ends git itself.
        if let Some(child) = &self.0 {
            kill_group(child);
        }
    }
}

/// Not reaped yet, so the group id cannot belong to anything else.
fn kill_group(child: &Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id().and_then(|id| i32::try_from(id).ok()) {
        use rustix::process::{Pid, Signal, kill_process_group};
        if let Some(group) = Pid::from_raw(pid) {
            // Gone already when this fails.
            let _ = kill_process_group(group, Signal::KILL);
        }
    }
    #[cfg(not(unix))]
    let _ = child;
}

/// Splits what git writes into lines (git ends a progress update with
/// `\r`), turns its own progress lines into progress and keeps the end of
/// the rest for an error.
#[derive(Default)]
struct Lines {
    partial: Vec<u8>,
    last: Option<(CloneStage, u8)>,
    tail: String,
}

impl Lines {
    fn feed(&mut self, bytes: &[u8], progress: &mut impl FnMut(CloneStage, u8)) {
        for &byte in bytes {
            if byte != b'\r' && byte != b'\n' {
                if self.partial.len() < TAIL {
                    self.partial.push(byte);
                }
                continue;
            }
            let line = String::from_utf8_lossy(&self.partial).into_owned();
            self.partial.clear();
            match stage(&line) {
                Some(now) if Some(now) != self.last => {
                    self.last = Some(now);
                    progress(now.0, now.1);
                }
                Some(_) => {}
                None if !line.trim().is_empty() && byte == b'\n' => self.keep(&line),
                None => {}
            }
        }
    }

    /// Keeps git's own lines; what the server wrote (`remote: ...`) could
    /// pass for Ovra's words, so it is left out, as are characters that
    /// hide or reorder text.
    fn keep(&mut self, line: &str) {
        if line.trim_start().starts_with("remote:") {
            return;
        }
        let line: String = line.chars().filter(|&c| !hides(c)).collect();
        self.tail.push_str(&line);
        self.tail.push('\n');
        if self.tail.len() > TAIL {
            let mut cut = self.tail.len() - TAIL;
            while !self.tail.is_char_boundary(cut) {
                cut += 1;
            }
            self.tail.drain(..cut);
        }
    }
}

/// A control character, or one that hides or reorders text.
fn hides(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00ad}'
                | '\u{061c}'
                | '\u{180e}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{feff}'
        )
}

/// The stage and percent of one of git's own progress lines, such as
/// `Receiving objects:  45% (450/1000), 1.20 MiB | 2.00 MiB/s`.
fn stage(line: &str) -> Option<(CloneStage, u8)> {
    let (name, rest) = line.split_once(':')?;
    let stage = match name {
        "Receiving objects" => CloneStage::Receiving,
        "Resolving deltas" => CloneStage::Resolving,
        "Updating files" => CloneStage::CheckingOut,
        _ => return None,
    };
    let percent = rest.trim_start().split_once('%')?.0.parse::<u8>().ok()?;
    Some((stage, percent.min(100)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_comes_only_from_gits_own_lines() {
        let mut lines = Lines::default();
        let mut seen = Vec::new();
        let text = "Cloning into 'r'...\nremote: Receiving objects: 99% (fake)\r\
                    remote: Enumerating objects: 5, done.\n\
                    Receiving objects:  10% (1/10)\rReceiving objects:  10% (1/10), 1 KiB\r\
                    Receiving objects: 100% (10/10), done.\n\
                    Resolving deltas:  50% (1/2)\rUpdating files: 100% (3/3), done.\n\
                    fatal: something\n";
        // Fed in small pieces, as a pipe may hand it over.
        for piece in text.as_bytes().chunks(7) {
            lines.feed(piece, &mut |s, p| seen.push((s, p)));
        }
        assert_eq!(
            seen,
            [
                (CloneStage::Receiving, 10),
                (CloneStage::Receiving, 100),
                (CloneStage::Resolving, 50),
                (CloneStage::CheckingOut, 100),
            ]
        );
        assert_eq!(lines.tail, "Cloning into 'r'...\nfatal: something\n");
    }

    #[test]
    fn the_kept_tail_stays_short() {
        let mut lines = Lines::default();
        let line = format!("{}\n", "é".repeat(500));
        for _ in 0..20 {
            lines.feed(line.as_bytes(), &mut |_, _| {});
        }
        assert!(lines.tail.len() <= TAIL);
        assert!(lines.tail.ends_with("é\n"));
    }

    #[test]
    fn failures_read_as_plain_messages() {
        let cases = [
            (
                "remote: Repository not found.\nfatal: repository 'https://t0ken@github.com/o/r/' not found",
                ErrorCode::NotFound,
            ),
            (
                "fatal: could not read Username for 'https://github.com': terminal prompts disabled",
                ErrorCode::Unavailable,
            ),
            (
                "git@github.com: Permission denied (publickey).",
                ErrorCode::Unavailable,
            ),
            (
                "Host key verification failed.\nfatal: Could not read from remote repository.",
                ErrorCode::Unavailable,
            ),
            (
                "fatal: unable to access 'https://nope.example/r/': Could not resolve host: nope.example",
                ErrorCode::Unavailable,
            ),
            ("fatal: transport 'file' not allowed", ErrorCode::BadRequest),
            (
                "fatal: early EOF at https://user:secret@h.example/r",
                ErrorCode::Internal,
            ),
            (
                "warning: templates not found in /x\nfatal: unable to access: SSL error",
                ErrorCode::Internal,
            ),
        ];
        let mut messages = Vec::new();
        for (said, code) in cases {
            let error = explain("github.com", said);
            assert_eq!(error.code, code, "{said}");
            assert!(!error.message.contains("secret") && !error.message.contains("t0ken"));
            messages.push(error.message);
        }
        insta::assert_snapshot!(messages.join("\n"));
    }
}
