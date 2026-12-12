//! Starting `gh`, `glab` and `git`: found on the person's `PATH` (as the runtime
//! finds `claude`), run without a shell with the person's environment plus
//! the variables that keep them from waiting for input, under a timeout,
//! and killed when the call is dropped. On Unix each runs in its own
//! process group, which is killed with it, so a helper git started (`ssh`,
//! a credential helper) ends too; on Windows only `gh` or `git` itself is
//! killed. Calls that reach a remote run ssh in batch mode, as a clone
//! does.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use ovra_services::Result;
use ovra_services::protocol::{ErrorCode, ProtocolError};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, Command};

use crate::parse::scrub;

/// `git fetch` and `git push`, which may wait on the network.
pub(crate) const GIT_TIMEOUT: Duration = Duration::from_secs(120);
/// Every `gh` and `glab` call, and the local `git` questions.
pub(crate) const GH_TIMEOUT: Duration = Duration::from_secs(30);

/// Added to the person's environment, which is otherwise passed unchanged:
/// `gh`, `glab` and git's credential helper find the login themselves.
pub(crate) const QUIET: [(&str, &str); 7] = [
    ("GH_PROMPT_DISABLED", "1"),
    ("GH_NO_UPDATE_NOTIFIER", "1"),
    ("NO_PROMPT", "1"),
    ("GLAB_CHECK_UPDATE", "false"),
    ("GLAB_SEND_TELEMETRY", "false"),
    ("NO_COLOR", "1"),
    ("GIT_TERMINAL_PROMPT", "0"),
];

/// The programs to run; `None` when not installed.
#[derive(Debug, Clone, Default)]
pub(crate) struct Programs {
    pub(crate) gh: Option<PathBuf>,
    pub(crate) glab: Option<PathBuf>,
    pub(crate) git: Option<PathBuf>,
}

impl Programs {
    /// The ones on the login shell's `PATH` (else Ovra's own), then where
    /// installers put them (a desktop app often starts without the
    /// shell's `PATH`). Looked up per call, so installing `gh` while Ovra
    /// runs is enough.
    pub(crate) fn find() -> Self {
        let path = search_path();
        Self {
            gh: find_in("gh", path.as_ref()),
            glab: find_in("glab", path.as_ref()),
            git: find_in("git", path.as_ref()),
        }
    }
}

/// The login shell's `PATH`, else Ovra's own.
fn search_path() -> Option<OsString> {
    ovra_services::child_path::or_inherited(std::env::var_os("PATH"))
}

/// The absolute directories of `path`, in order.
fn absolute_dirs(path: Option<&OsString>) -> Vec<PathBuf> {
    path.map(|p| {
        std::env::split_paths(p)
            .filter(|d| d.is_absolute())
            .collect()
    })
    .unwrap_or_default()
}

/// `name` in an absolute directory of `path` or of the installers' usual
/// ones. On Windows only `<name>.exe`: a `.cmd` would run through `cmd`.
fn find_in(name: &str, path: Option<&OsString>) -> Option<PathBuf> {
    let mut dirs = absolute_dirs(path);
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
        name.to_owned()
    };
    dirs.into_iter()
        .map(|dir| dir.join(&file))
        .find(|candidate| candidate.is_file())
}

/// What a finished process wrote.
#[derive(Debug)]
pub(crate) struct Output {
    pub(crate) success: bool,
    pub(crate) code: Option<i32>,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

/// A started child that, unless it was waited for, is killed with its
/// process group when dropped (a timeout or a dropped call). It is not
/// reaped before that, so the group id cannot belong to anything else.
struct Group(Child);

impl Drop for Group {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Some(pid) = self.0.id().and_then(|id| i32::try_from(id).ok()) {
            use rustix::process::{Pid, Signal, kill_process_group};
            if let Some(group) = Pid::from_raw(pid) {
                // Gone already when this fails.
                let _ = kill_process_group(group, Signal::KILL);
            }
        }
        // Then `kill_on_drop` ends the child itself, on every system.
    }
}

async fn read_all(pipe: Option<impl AsyncRead + Unpin>) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    if let Some(mut pipe) = pipe {
        pipe.read_to_end(&mut bytes).await?;
    }
    Ok(bytes)
}

/// Runs `program args` in `dir` with `stdin` (or none) and waits at most
/// `limit`. `what` names it in errors, such as `git push`.
pub(crate) async fn run(
    program: &Path,
    dir: &Path,
    what: &str,
    args: &[&str],
    stdin: Option<&str>,
    limit: Duration,
) -> Result<Output> {
    run_with(program, dir, what, args, stdin, limit, None, &[]).await
}

/// `git <args>` in the repository at `root` that talks to a remote
/// (`fetch`, `push`, `ls-remote`), with ssh in batch mode as a clone runs
/// it: a host key or passphrase prompt fails at once instead of waiting
/// on the terminal the daemon was started from until the timeout.
pub(crate) async fn run_remote(
    git: &Path,
    root: &Path,
    what: &str,
    args: &[&str],
) -> Result<Output> {
    let env = std::env::var("GIT_SSH_COMMAND").ok();
    let git_ssh = std::env::var_os("GIT_SSH").is_some();
    let ssh = repo_ssh(git, root, env.as_deref(), git_ssh).await;
    let ssh = ssh.as_deref().map(|ssh| ("GIT_SSH_COMMAND", ssh));
    run_with(git, root, what, args, None, GIT_TIMEOUT, ssh, &[]).await
}

/// The `GIT_SSH_COMMAND` for a remote call in the repository at `root`:
/// the ssh command git would use there (`env`, then the repository's
/// effective `core.sshCommand`, includes resolved, then `GIT_SSH`, then
/// `ssh`) in batch mode; `None` keeps git's own choice when the config
/// could not be read.
pub(crate) async fn repo_ssh(
    git: &Path,
    root: &Path,
    env: Option<&str>,
    git_ssh: bool,
) -> Option<String> {
    if env.is_some_and(|e| !e.trim().is_empty()) {
        return crate::clone::batch_ssh(env, None, git_ssh);
    }
    let args = ["config", "--get", "core.sshCommand"];
    let config = run(git, root, "git config", &args, None, GH_TIMEOUT)
        .await
        .ok()?;
    let config = match config.code {
        Some(0) => Some(config.stdout),
        // "None set".
        Some(1) => None,
        _ => return None,
    };
    crate::clone::batch_ssh(None, config.as_deref(), git_ssh)
}

/// [`run`] without the variables `drop`: a question about a host that
/// must not carry a token from the environment to it.
pub(crate) async fn run_without(
    program: &Path,
    dir: &Path,
    what: &str,
    args: &[&str],
    drop: &[&str],
) -> Result<Output> {
    run_with(program, dir, what, args, None, GH_TIMEOUT, None, drop).await
}

/// [`run`] with one more variable, which wins over the person's, and
/// without the variables `drop`.
#[allow(clippy::too_many_arguments)]
async fn run_with(
    program: &Path,
    dir: &Path,
    what: &str,
    args: &[&str],
    stdin: Option<&str>,
    limit: Duration,
    var: Option<(&str, &str)>,
    drop: &[&str],
) -> Result<Output> {
    let mut command = Command::new(program);
    command.envs(var);
    for name in drop {
        command.env_remove(name);
    }
    #[cfg(unix)]
    command.process_group(0);
    command
        .env(
            "PATH",
            ovra_services::child_path::absolute(std::env::var_os("PATH")),
        )
        .args(args)
        .envs(QUIET)
        .current_dir(dir)
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let work = async {
        let mut child = Group(command.spawn()?);
        let pipe = child.0.stdin.take();
        let feed = async move {
            if let (Some(mut pipe), Some(text)) = (pipe, stdin) {
                // A process that exits without reading closes the pipe;
                // its exit status says what happened.
                let _ = pipe.write_all(text.as_bytes()).await;
            }
        };
        let (stdout, stderr) = (child.0.stdout.take(), child.0.stderr.take());
        let ((), stdout, stderr, status) =
            tokio::join!(feed, read_all(stdout), read_all(stderr), child.0.wait());
        std::io::Result::Ok((status?, stdout?, stderr?))
    };
    let output = tokio::time::timeout(limit, work)
        .await
        .map_err(|_| {
            // A call that hangs waits on the network or a remote server.
            ProtocolError::new(
                ErrorCode::Offline,
                format!("{what} did not finish within {} s", limit.as_secs()),
            )
        })?
        .map_err(|e| {
            ProtocolError::new(ErrorCode::Internal, format!("could not run {what}: {e}"))
        })?;
    let (status, stdout, stderr) = output;
    Ok(Output {
        success: status.success(),
        code: status.code(),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    })
}

/// An error for a process that failed: the end of what it wrote to stderr,
/// without the user part of any URL in it. Scrubbed before it is cut: a
/// cut inside a URL would leave `token@host` without its `://`.
pub(crate) fn failed(what: &str, output: &Output) -> ProtocolError {
    let scrubbed = scrub(output.stderr.trim());
    let text = scrubbed.as_str();
    let mut start = text.len().saturating_sub(1000);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    let code = if unreachable(text) {
        ErrorCode::Offline
    } else {
        ErrorCode::Internal
    };
    ProtocolError::new(code, format!("{what} failed: {}", &text[start..]))
}

/// What `git`, `ssh`, `curl` (under git), `gh` and `glab` write when the
/// network or the remote server could not be reached, or the server said
/// it is down for now: the same call may work later. The one place that
/// tells it, for every call that reaches a remote.
const UNREACHABLE: [&str; 20] = [
    "Could not resolve host",
    "Could not resolve hostname",
    "Temporary failure in name resolution",
    "no such host",
    "Network is unreachable",
    "network is unreachable",
    "Connection timed out",
    "Operation timed out",
    "Connection refused",
    "connection refused",
    "Connection reset",
    "Failed to connect to",
    "error connecting to",
    "i/o timeout",
    "TLS handshake timeout",
    "The requested URL returned error: 50",
    "Service Unavailable",
    "HTTP 502",
    "HTTP 503",
    "HTTP 504",
];

/// Whether stderr `text` says the network or the remote could not be
/// reached ([`UNREACHABLE`]). Lines the server wrote (`remote: `, a hook's
/// words) never count: a server that answered was reached, and its words
/// must not turn a refusal into a try again.
pub(crate) fn unreachable(text: &str) -> bool {
    text.lines()
        .filter(|line| !line.trim_start().starts_with("remote:"))
        .any(|line| UNREACHABLE.iter().any(|said| line.contains(said)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "linux")]
    use ovra_services::fakes::wait;

    #[test]
    fn only_what_this_computer_says_about_reaching_the_remote_reads_as_offline() {
        let code = |stderr: &str| {
            let output = Output {
                success: false,
                code: Some(1),
                stdout: String::new(),
                stderr: stderr.to_owned(),
            };
            failed("git push", &output).code
        };
        let cases = [
            (
                "fatal: unable to access 'https://h.example/r/': Could not resolve host: h.example",
                ErrorCode::Offline,
            ),
            (
                "ssh: connect to host h.example port 22: Connection timed out",
                ErrorCode::Offline,
            ),
            // A server hook's words: the server answered.
            (
                "remote: CI could not be reached: Connection refused\n\
                 To h.example:o/r.git\n ! [remote rejected] ovra/t1 -> ovra/t1 (pre-receive hook declined)",
                ErrorCode::Internal,
            ),
            (
                "git@h.example: Permission denied (publickey).\n\
                 fatal: Could not read from remote repository.",
                ErrorCode::Internal,
            ),
            (
                "fatal: Authentication failed for 'https://h.example/r/'",
                ErrorCode::Internal,
            ),
        ];
        for (stderr, want) in cases {
            assert_eq!(code(stderr), want, "{stderr}");
        }
    }

    #[test]
    fn programs_are_found_only_in_absolute_directories() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let file = if cfg!(windows) { "gh.exe" } else { "gh" };
        std::fs::write(dir.path().join(file), "").unwrap_or_else(|e| panic!("{e}"));
        let path = std::env::join_paths([Path::new("relative"), dir.path()])
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(find_in("gh", Some(&path)), Some(dir.path().join(file)));
        let relative = OsString::from(".");
        assert_ne!(
            find_in("Cargo.toml", Some(&relative)),
            Some(PathBuf::from("./Cargo.toml"))
        );
    }

    #[test]
    fn an_error_is_scrubbed_before_it_is_cut() {
        // The cut falls inside the URL's user part, after its `://`.
        let stderr = format!(
            "{}https://user:secret@h.example {}",
            "a".repeat(100),
            "b".repeat(980)
        );
        let output = Output {
            success: false,
            code: Some(128),
            stdout: String::new(),
            stderr,
        };
        let message = failed("git push", &output).message;
        assert!(!message.contains("cret"), "{message}");
        assert!(message.ends_with(&"b".repeat(980)), "{message}");
    }

    /// A script standing in for git: `config` answers `config` (exit 1
    /// when `None`), anything else writes `GIT_SSH_COMMAND` to `ssh`.
    #[cfg(unix)]
    fn fake_git(dir: &Path, config: Option<&str>) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let answer = match config {
            Some(command) => format!("echo '{command}'"),
            None => "exit 1".to_owned(),
        };
        let script = dir.join("git");
        let text = format!(
            "#!/bin/sh\nif [ \"$1\" = config ]; then {answer}; exit; fi\n\
             printf '%s' \"$GIT_SSH_COMMAND\" > \"{}\"\n",
            dir.join("ssh").display()
        );
        std::fs::write(&script, text).unwrap_or_else(|e| panic!("{e}"));
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(&script, mode).unwrap_or_else(|e| panic!("{e}"));
        script
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn remote_calls_keep_the_repositorys_ssh_and_never_ask() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let folder = |name: &str| {
            let folder = dir.path().join(name);
            std::fs::create_dir(&folder).unwrap_or_else(|e| panic!("{e}"));
            folder
        };
        let (own, other, none) = (folder("own"), folder("other"), folder("none"));
        let git = fake_git(&own, Some("ssh -i /k/id"));
        let kept = Some("ssh -i /k/id -o BatchMode=yes".to_owned());
        assert_eq!(repo_ssh(&git, dir.path(), None, false).await, kept);
        let env = Some("ssh -p 2 -o BatchMode=yes".to_owned());
        assert_eq!(
            repo_ssh(&git, dir.path(), Some("ssh -p 2"), false).await,
            env
        );
        // Another program than ssh may not take `-o`: git keeps its choice.
        let plink = fake_git(&other, Some("plink -batch"));
        assert_eq!(repo_ssh(&plink, dir.path(), None, false).await, None);
        let unset = fake_git(&none, None);
        let batch = Some("ssh -o BatchMode=yes".to_owned());
        assert_eq!(repo_ssh(&unset, dir.path(), None, false).await, batch);
        assert_eq!(repo_ssh(&unset, dir.path(), None, true).await, None);

        if std::env::var_os("GIT_SSH_COMMAND").is_none() && std::env::var_os("GIT_SSH").is_none() {
            let pushed = run_remote(&unset, dir.path(), "git push", &["push"]).await;
            assert!(pushed.is_ok_and(|p| p.success));
            let ssh = std::fs::read_to_string(none.join("ssh")).unwrap_or_default();
            assert_eq!(ssh, "ssh -o BatchMode=yes");
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_question_about_a_host_runs_without_the_variables_it_drops() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let env = |drop: &'static [&'static str]| {
            let dir = dir.path().to_path_buf();
            async move {
                let program = Path::new("/usr/bin/env");
                let out = run_without(program, &dir, "env", &[], drop).await;
                out.map(|o| o.stdout).unwrap_or_default()
            }
        };
        // HOME stands in for a token: the test cannot set one safely.
        assert!(env(&[]).await.lines().any(|l| l.starts_with("HOME=")));
        let without = env(&["HOME"]).await;
        assert!(
            !without.lines().any(|l| l.starts_with("HOME=")),
            "{without}"
        );
        assert!(without.lines().any(|l| l == "NO_PROMPT=1"), "{without}");
    }

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn a_dropped_call_kills_what_the_program_started() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (script, pid) = (dir.path().join("git"), dir.path().join("pid"));
        let text = "#!/bin/sh\nsleep 600 &\necho $! > \"$1.tmp\"\nmv \"$1.tmp\" \"$1\"\n\
                    exec sleep 600\n";
        std::fs::write(&script, text).unwrap_or_else(|e| panic!("{e}"));
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(&script, mode).unwrap_or_else(|e| panic!("{e}"));
        let arg = pid.to_string_lossy().into_owned();
        let args = [arg.as_str()];
        let started = run(&script, dir.path(), "git", &args, None, GIT_TIMEOUT);
        let written = async {
            wait::until("the child's pid written", || pid.exists()).await;
        };
        tokio::select! {
            ran = started => panic!("finished: {ran:?}"),
            () = written => {}
        }
        let pid = std::fs::read_to_string(&pid).unwrap_or_default();
        let stat = format!("/proc/{}/stat", pid.trim());
        // Dead (gone, or a zombie nobody reaped yet) soon after the drop.
        wait::until_blocking(&format!("{stat} to end"), || {
            let state = std::fs::read_to_string(&stat).unwrap_or_default();
            let state = state.rsplit(") ").next().and_then(|s| s.chars().next());
            matches!(state, None | Some('Z' | 'X'))
        });
    }
}
