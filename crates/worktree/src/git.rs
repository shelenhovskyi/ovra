//! Running `git` and temporary index files.
//!
//! Every command runs without a terminal prompt and without the `GIT_*`
//! variables a parent process may have set, so it only ever sees the
//! repository of its own directory and the real index unless it asks for a
//! [`TempIndex`].

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::io::{Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use ovra_services::Result;
use ovra_services::protocol::{ErrorCode, ProtocolError};

/// Variables that would point git at another repository, index or tree.
const INHERITED: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
    "GIT_LITERAL_PATHSPECS",
    "GIT_GLOB_PATHSPECS",
    "GIT_ICASE_PATHSPECS",
];

pub(crate) fn internal(what: impl std::fmt::Display) -> ProtocolError {
    ProtocolError::new(ErrorCode::Internal, what.to_string())
}

/// The git to run. On Windows `git` on the PATH is usually a launcher that
/// starts the real `git.exe` as a second process, and on macOS
/// `/usr/bin/git` is a shim that asks `xcrun` for the developer tools' git
/// first (26 ms a call instead of 11 ms on a CI Mac); with dozens of git
/// calls per review that adds up, so the real one is used if it works.
/// Elsewhere the one on the `PATH` git gets, by its path: a program the
/// child's own `PATH` must find is started with a slower fork. Not on that
/// `PATH` (an app `launchd` started), it is looked for where git is usually
/// installed. The core outlives its windows, and the real git of a
/// Homebrew install lies in a versioned folder an upgrade removes: a git
/// gone since it was found is looked for again.
pub(crate) fn program() -> PathBuf {
    static PROGRAM: Mutex<Option<PathBuf>> = Mutex::new(None);
    cached(
        &mut PROGRAM.lock().unwrap_or_else(PoisonError::into_inner),
        find,
    )
}

/// The git in `slot`, unless it was found by its path and is gone.
fn cached(slot: &mut Option<PathBuf>, find: impl FnOnce() -> PathBuf) -> PathBuf {
    match &*slot {
        Some(git) if !git.is_absolute() || git.is_file() => git.clone(),
        _ => slot.insert(find()).clone(),
    }
}

fn find() -> PathBuf {
    let name = if cfg!(windows) { "git.exe" } else { "git" };
    let on_path = ovra_services::child_path::find(name, std::env::var_os("PATH"));
    if cfg!(windows) {
        let launcher = on_path.unwrap_or_else(|| PathBuf::from("git"));
        return real_git(&launcher).unwrap_or(launcher);
    }
    let Some(git) = on_path else {
        return PathBuf::from("git");
    };
    if cfg!(target_os = "macos") {
        return real_git(&git).unwrap_or(git);
    }
    git
}

/// Why `command` (git) did not start, in words: a missing folder or a git
/// not found rather than the system's "No such file or directory".
fn not_started(command: &Command, e: &std::io::Error) -> ProtocolError {
    // Windows says "The directory name is invalid" (os error 267), not
    // NotFound, for a missing folder: look at the folder first.
    if let Some(dir) = command.get_current_dir().filter(|dir| !dir.is_dir()) {
        return internal(format!("The folder {} is missing.", dir.display()));
    }
    if e.kind() == std::io::ErrorKind::NotFound {
        return internal("Git was not found on this computer.");
    }
    internal(format!("Git could not start: {e}"))
}

/// The version `git --version` prints, such as `2.47.1`; `None` when
/// there is no git to start. A git that starts but fails (the macOS stub
/// without the developer tools) is an error with its first line.
pub(crate) fn installed_version() -> Result<Option<String>> {
    let started = Command::new(program())
        .arg("--version")
        .env(
            "PATH",
            ovra_services::child_path::absolute(std::env::var_os("PATH")),
        )
        .stdin(Stdio::null())
        .output();
    let out = match started {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(internal(format!("git --version could not start: {e}"))),
        Ok(out) => out,
    };
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let line = stderr.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
        let line: String = line.trim().chars().take(200).collect();
        return Err(internal(format!("git --version failed: {line}")));
    }
    Ok(Some(version_of(&String::from_utf8_lossy(&out.stdout))))
}

/// `2.39.3` of `git version 2.39.3 (Apple Git-145)`.
fn version_of(text: &str) -> String {
    let text = text.trim();
    let text = text.strip_prefix("git version ").unwrap_or(text);
    text.split_whitespace().next().unwrap_or(text).to_owned()
}

/// `<prefix>/bin/git` (`git.exe` on Windows) next to its libraries, found from the exec path
/// `<prefix>/libexec/git-core`, if it runs.
fn real_git(launcher: &Path) -> Option<PathBuf> {
    let ok = |program: &OsStr, arg: &str| {
        Command::new(program)
            .arg(arg)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|out| out.status.success())
    };
    let name = if cfg!(windows) { "git.exe" } else { "git" };
    let exec_path = ok(launcher.as_os_str(), "--exec-path")?;
    let exec_path = PathBuf::from(String::from_utf8_lossy(&exec_path.stdout).trim());
    let real = exec_path.parent()?.parent()?.join("bin").join(name);
    ok(real.as_os_str(), "--version").map(|_| real)
}

#[cfg(windows)]
const TAG: &str = "worktree";

/// An empty folder this process made in the user's temporary folder, else
/// `NUL` (a device in every folder, so no hook is found below it either,
/// though that is not verified on every Windows).
#[cfg(windows)]
fn empty_dir() -> String {
    static DIR: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let made = || {
        let base = std::env::temp_dir();
        let pid = std::process::id();
        // Made here, not found: one someone else made may hold hooks.
        (0..100).find_map(|n| {
            let dir = base.join(format!("ovra-no-hooks-{TAG}-{pid}-{n}"));
            std::fs::create_dir(&dir).ok()?;
            dir.into_os_string().into_string().ok()
        })
    };
    DIR.get_or_init(|| made().unwrap_or_else(|| "NUL".to_owned()))
        .clone()
}

/// One `git` invocation in a directory.
#[derive(Debug)]
pub(crate) struct Git {
    command: Command,
    name: String,
    input: Option<Vec<u8>>,
    /// For `git worktree`: the repository's lock, held while git runs.
    one_at_a_time: Option<Arc<Mutex<()>>>,
}

/// One lock per repository folder for the `git worktree` commands Ovra runs.
/// git writes a new worktree's entry under `.git/worktrees` file by file and
/// every `git worktree` command reads all entries, so one that runs while
/// another adds fails with "failed to read .git/worktrees/<name>/commondir".
fn worktree_lock(dir: &Path) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> = OnceLock::new();
    let key = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let mut locks = LOCKS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    Arc::clone(locks.entry(key).or_default())
}

impl Git {
    /// `git <subcommand>` in `dir`. Pathspecs are literal: file names with
    /// `*` or a leading `:` mean exactly that file.
    pub(crate) fn new(dir: &Path, subcommand: &str) -> Self {
        Self::build(dir, subcommand, true, false)
    }

    /// As [`Git::new`], and no hook of the repository can run, whatever
    /// `core.hooksPath` says (`reference-transaction` runs on any ref
    /// update). Not for commands that read where hooks are. `/dev/null` is
    /// no folder, so no hook is found below it; Windows has no such file,
    /// so an empty folder of Ovra's own stands in.
    pub(crate) fn without_hooks(dir: &Path, subcommand: &str) -> Self {
        Self::build(dir, subcommand, true, true)
    }

    /// `git <subcommand>` that runs the person's hooks (commit, switch), as
    /// in their terminal. git hands `--literal-pathspecs` and every `-c` on
    /// to hooks and to the git commands they run (`GIT_LITERAL_PATHSPECS`,
    /// `GIT_CONFIG_PARAMETERS`), so only the options that keep repository
    /// content from running or writing `.git` are given; the ones that
    /// change how pathspecs and names read are not.
    pub(crate) fn with_hooks(dir: &Path, subcommand: &str) -> Self {
        Self::build(dir, subcommand, false, false)
    }

    fn build(dir: &Path, subcommand: &str, ours: bool, no_hooks: bool) -> Self {
        #[cfg(test)]
        ran()
            .entry(dir.to_path_buf())
            .or_default()
            .push(subcommand.to_owned());
        let mut command = Command::new(program());
        command.env(
            "PATH",
            ovra_services::child_path::absolute(std::env::var_os("PATH")),
        );
        if ours {
            command.args(["--literal-pathspecs", "-c", "core.quotepath=off"]);
        }
        command
            // Never run a configured file monitor, and refuse `.git` paths
            // in every spelling some disk treats as `.git`.
            .args(["-c", "core.fsmonitor=false"])
            .args(["-c", "core.protectNTFS=true", "-c", "core.protectHFS=true"])
            // Never look into or recurse into a submodule: an agent may have
            // changed one, and git would run that repository's config.
            .args(["-c", "diff.ignoreSubmodules=all"])
            .args(["-c", "submodule.recurse=false"]);
        if no_hooks {
            #[cfg(windows)]
            let none = empty_dir();
            #[cfg(not(windows))]
            let none = "/dev/null";
            command.arg("-c").arg(format!("core.hooksPath={none}"));
        }
        command
            .arg(subcommand)
            .current_dir(dir)
            .env("GIT_TERMINAL_PROMPT", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // `status` asks each submodule for its own status unless told not
        // to. `diff-tree` compares trees only, never a submodule's files,
        // but would hide a changed submodule commit when a `.gitmodules`
        // (which an agent can write) says `ignore = all`: a review must
        // always see it.
        match subcommand {
            "status" => {
                command.arg("--ignore-submodules=all");
            }
            "diff-tree" => {
                command.arg("--ignore-submodules=none");
            }
            _ => {}
        }
        for var in INHERITED {
            command.env_remove(var);
        }
        Self {
            command,
            name: subcommand.to_owned(),
            input: None,
            one_at_a_time: (subcommand == "worktree").then(|| worktree_lock(dir)),
        }
    }

    pub(crate) fn arg(mut self, arg: impl AsRef<OsStr>) -> Self {
        self.command.arg(arg);
        self
    }

    pub(crate) fn args<S: AsRef<OsStr>>(mut self, args: impl IntoIterator<Item = S>) -> Self {
        self.command.args(args);
        self
    }

    pub(crate) fn env(mut self, key: &str, value: impl AsRef<OsStr>) -> Self {
        self.command.env(key, value);
        self
    }

    /// Uses `index` instead of the real index.
    pub(crate) fn index(self, index: &TempIndex) -> Self {
        self.env("GIT_INDEX_FILE", &index.path)
    }

    /// Feeds `input` on stdin.
    pub(crate) fn input(mut self, input: impl Into<Vec<u8>>) -> Self {
        self.input = Some(input.into());
        self.command.stdin(Stdio::piped());
        self
    }

    /// Runs to the end; fails only if git could not be started.
    pub(crate) fn output(mut self) -> Result<Output> {
        let lock = self.one_at_a_time.take();
        let _turn = lock
            .as_deref()
            .map(|lock| lock.lock().unwrap_or_else(PoisonError::into_inner));
        let mut child = self
            .command
            .spawn()
            .map_err(|e| not_started(&self.command, &e))?;
        if let (Some(input), Some(mut stdin)) = (self.input.take(), child.stdin.take()) {
            // A git that exits early closes the pipe; its status says why.
            let _ = stdin.write_all(&input);
        }
        child
            .wait_with_output()
            .map_err(|e| internal(format!("git {}: {e}", self.name)))
    }

    /// Runs to the end, unless `stop` is set or `limit` passes first: then
    /// git and everything it started in its process group (hooks, gpg) are
    /// ended. Never waits past that for its output: something a hook left
    /// running may hold the pipes open.
    pub(crate) fn output_until(mut self, stop: &AtomicBool, limit: Duration) -> Result<Ended> {
        let lock = self.one_at_a_time.take();
        let _turn = lock
            .as_deref()
            .map(|lock| lock.lock().unwrap_or_else(PoisonError::into_inner));
        #[cfg(unix)]
        {
            // Its own process group, so that its hooks end with it.
            use std::os::unix::process::CommandExt as _;
            self.command.process_group(0);
        }
        let mut child = self
            .command
            .spawn()
            .map_err(|e| not_started(&self.command, &e))?;
        if let (Some(input), Some(mut stdin)) = (self.input.take(), child.stdin.take()) {
            // Off this thread: a git stuck in a hook may never read it.
            thread::spawn(move || stdin.write_all(&input));
        }
        let pipes = [
            Pipe::drain(child.stdout.take()),
            Pipe::drain(child.stderr.take()),
        ];
        let failed = |e: std::io::Error| internal(format!("git {}: {e}", self.name));
        let started = Instant::now();
        let over = || -> Option<fn(Output) -> Ended> {
            if stop.load(Ordering::Relaxed) {
                Some(Ended::Stopped)
            } else if started.elapsed() >= limit {
                Some(Ended::TimedOut)
            } else {
                None
            }
        };
        let mut pause = Pause::default();
        let (status, how) = loop {
            if let Some(status) = child.try_wait().map_err(failed)? {
                break (status, None);
            }
            if let Some(how) = over() {
                break (end(&mut child).map_err(failed)?, Some(how));
            }
            pause.wait(limit.saturating_sub(started.elapsed()));
        };
        // After an end, a grace for the last output; else as long as the
        // call may still run.
        let ended = Instant::now();
        let done = || match how {
            Some(_) => ended.elapsed() >= END_GRACE,
            None => over().is_some(),
        };
        let [stdout, stderr] = pipes.map(|pipe| pipe.collect(&done));
        let out = Output {
            status,
            stdout,
            stderr,
        };
        Ok(match how {
            None => Ended::Exited(out),
            Some(how) => how(out),
        })
    }

    /// Stdout of a successful run; otherwise an error with git's message.
    pub(crate) fn run(self) -> Result<Vec<u8>> {
        let name = self.name.clone();
        let out = self.output()?;
        if out.status.success() {
            return Ok(out.stdout);
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        Err(internal(format!("git {name}: {}", stderr.trim())))
    }

    /// Stdout of a successful run as trimmed text.
    pub(crate) fn text(self) -> Result<String> {
        let out = self.run()?;
        String::from_utf8(out)
            .map(|s| s.trim().to_owned())
            .map_err(|_| internal("git printed invalid UTF-8"))
    }

    /// Trimmed stdout if git succeeded, `None` if it exited with an error.
    pub(crate) fn try_text(self) -> Result<Option<String>> {
        let out = self.output()?;
        Ok(out
            .status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned()))
    }
}

/// How [`Git::output_until`] ended, with what git and its hooks printed.
#[derive(Debug)]
pub(crate) enum Ended {
    Exited(Output),
    /// Its `stop` was set.
    Stopped(Output),
    /// It ran past its limit.
    TimedOut(Output),
}

/// The most bytes kept of one pipe of [`Git::output_until`].
const MAX_PIPE: usize = 256 * 1024;

/// How long git may take to clean up (its lock files) once told to end,
/// and how long its output is waited for after an end.
const END_GRACE: Duration = Duration::from_secs(2);

/// Growing pauses between two looks at a running git: short at first, as
/// most commits take milliseconds.
#[derive(Debug)]
struct Pause(Duration);

impl Default for Pause {
    fn default() -> Self {
        Self(Duration::from_millis(1))
    }
}

impl Pause {
    const MAX: Duration = Duration::from_millis(25);

    fn wait(&mut self, at_most: Duration) {
        thread::sleep(self.0.min(at_most));
        self.0 = (self.0 * 2).min(Self::MAX);
    }
}

/// One output pipe, read on a thread of its own as it comes.
#[derive(Debug)]
struct Pipe {
    bytes: Arc<Mutex<Vec<u8>>>,
    closed: Receiver<()>,
}

impl Pipe {
    fn drain(pipe: Option<impl Read + Send + 'static>) -> Self {
        let bytes = Arc::new(Mutex::new(Vec::new()));
        let (tx, closed) = mpsc::channel();
        if let Some(mut pipe) = pipe {
            let bytes = bytes.clone();
            thread::spawn(move || {
                let mut chunk = [0; 8192];
                while let Ok(n @ 1..) = pipe.read(&mut chunk) {
                    let mut bytes = bytes.lock().unwrap_or_else(PoisonError::into_inner);
                    let room = MAX_PIPE.saturating_sub(bytes.len());
                    bytes.extend_from_slice(&chunk[..n.min(room)]);
                }
                let _ = tx.send(());
            });
        }
        Self { bytes, closed }
    }

    /// What came until the pipe closed, or until `done` says to stop waiting.
    fn collect(self, done: &impl Fn() -> bool) -> Vec<u8> {
        while let Err(RecvTimeoutError::Timeout) = self.closed.recv_timeout(Pause::MAX) {
            if done() {
                break;
            }
        }
        std::mem::take(&mut *self.bytes.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// Ends git and what it started: asked first, so that git removes its lock
/// files, then forced. git is not reaped before the forced end, so its
/// process group id cannot belong to anything else yet. On Windows only git
/// itself is ended; a hook it started may outlive it.
fn end(child: &mut Child) -> std::io::Result<ExitStatus> {
    #[cfg(unix)]
    {
        use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, waitid};
        let group = Pid::from_child(child);
        // Gone already when this fails; `wait` says how it ended.
        let _ = kill_process_group(group, Signal::TERM);
        let asked = Instant::now();
        let mut pause = Pause::default();
        let peek = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
        while asked.elapsed() < END_GRACE {
            if waitid(WaitId::Pid(group), peek)?.is_some() {
                break;
            }
            pause.wait(END_GRACE.saturating_sub(asked.elapsed()));
        }
        // A hook that ignored the request, or git itself.
        let _ = kill_process_group(group, Signal::KILL);
    }
    #[cfg(not(unix))]
    child.kill()?;
    child.wait()
}

/// Splits `-z` output into its NUL-terminated fields.
pub(crate) fn fields(out: &[u8]) -> impl Iterator<Item = String> + '_ {
    out.split(|b| *b == 0)
        .filter(|f| !f.is_empty())
        .map(|f| String::from_utf8_lossy(f).into_owned())
}

/// The commit `rev` names in the repository of `dir`, or `NotFound`.
/// Commits never change: one that was found once is not asked again.
fn found() -> MutexGuard<'static, HashSet<(PathBuf, String)>> {
    static FOUND: OnceLock<Mutex<HashSet<(PathBuf, String)>>> = OnceLock::new();
    FOUND
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// `id` names a commit in the repository at `dir`, just written there.
pub(crate) fn known_commit(dir: &Path, id: &str) {
    found().insert((dir.to_path_buf(), id.to_owned()));
}

/// The tree of each snapshot this process wrote, by folder and commit id.
fn snapshot_trees() -> MutexGuard<'static, HashMap<(PathBuf, String), String>> {
    static TREES: OnceLock<Mutex<HashMap<(PathBuf, String), String>>> = OnceLock::new();
    TREES
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// `id` is a snapshot of `tree` just written in the repository at `dir`.
pub(crate) fn known_snapshot(dir: &Path, id: &str, tree: &str) {
    known_commit(dir, id);
    let mut trees = snapshot_trees();
    if trees.len() >= 4096 {
        trees.clear();
    }
    trees.insert((dir.to_path_buf(), id.to_owned()), tree.to_owned());
}

/// The tree `rev` names, when it is a tree or a snapshot this process
/// wrote; `rev` itself otherwise.
pub(crate) fn tree_of(dir: &Path, rev: &str) -> String {
    snapshot_trees()
        .get(&(dir.to_path_buf(), rev.to_owned()))
        .cloned()
        .unwrap_or_else(|| rev.to_owned())
}

pub(crate) fn commit_id(dir: &Path, rev: &str) -> Result<String> {
    let key = (dir.to_path_buf(), rev.to_owned());
    if found().contains(&key) {
        return Ok(rev.to_owned());
    }
    let id = Git::new(dir, "rev-parse")
        .args(["--verify", "--quiet", "--end-of-options"])
        .arg(format!("{rev}^{{commit}}"))
        .try_text()?
        .ok_or_else(|| {
            ProtocolError::new(ErrorCode::NotFound, format!("commit {rev} not found"))
        })?;
    if id == rev {
        found().insert(key);
    }
    Ok(id)
}

/// The commit HEAD points at; `None` before the first commit.
pub(crate) fn head(dir: &Path) -> Result<Option<String>> {
    if let Some(head) = head_from_files(&dirs(dir)?) {
        return Ok(head);
    }
    Git::new(dir, "rev-parse")
        .args(["--verify", "--quiet", "HEAD^{commit}"])
        .try_text()
}

/// HEAD read from the files git keeps it in, without starting git (a
/// snapshot needs it each time); `None` when git has to say.
fn head_from_files(dirs: &Dirs) -> Option<Option<String>> {
    let is_id = |s: &str| {
        matches!(s.len(), 40 | 64) && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    };
    if dirs.common.join("reftable").exists() {
        return None;
    }
    let head = std::fs::read_to_string(dirs.git_dir.join("HEAD")).ok()?;
    let head = head.trim();
    let Some(name) = head.strip_prefix("ref: ") else {
        return is_id(head).then(|| Some(head.to_owned()));
    };
    if !name.starts_with("refs/heads/") || name.split('/').any(|p| p.is_empty() || p == "..") {
        return None;
    }
    match std::fs::read_to_string(dirs.common.join(name)) {
        Ok(id) => return is_id(id.trim()).then(|| Some(id.trim().to_owned())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return None,
    }
    let packed = match std::fs::read_to_string(dirs.common.join("packed-refs")) {
        Ok(packed) => packed,
        // A branch with no commit yet.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(None),
        Err(_) => return None,
    };
    let id = packed
        .lines()
        .filter_map(|line| line.split_once(' '))
        .find(|(id, line_name)| *line_name == name && is_id(id))
        .map(|(id, _)| id.to_owned());
    Some(id)
}

static NEXT_INDEX: AtomicU64 = AtomicU64::new(0);

/// An index file of our own in the repository's git directory, deleted on
/// drop. The real index, HEAD and the stash never change through it.
#[derive(Debug)]
pub(crate) struct TempIndex {
    path: PathBuf,
}

impl TempIndex {
    /// An index that does not exist yet: git starts it empty.
    pub(crate) fn empty(dir: &Path) -> Result<Self> {
        Ok(Self::at(&dirs(dir)?.git_dir))
    }

    /// A copy of `source`, or an empty index if there is none. The copy
    /// keeps the source's modification time: git compares file times with
    /// it to spot files changed in the same second the index was written.
    fn copy_of(git_dir: &Path, source: &Path) -> Result<Self> {
        let index = Self::at(git_dir);
        let fail = |e: std::io::Error| internal(format!("cannot copy the index: {e}"));
        let modified = match std::fs::metadata(source).and_then(|m| m.modified()) {
            Ok(modified) => modified,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(index),
            Err(e) => return Err(fail(e)),
        };
        std::fs::copy(source, &index.path).map_err(fail)?;
        std::fs::File::options()
            .write(true)
            .open(&index.path)
            .and_then(|f| f.set_modified(modified))
            .map_err(fail)?;
        Ok(index)
    }

    /// Keeps the file at `to` instead of deleting it.
    fn keep_as(self, to: &Path) {
        // Losing a race with another snapshot only loses a cache.
        let _ = std::fs::rename(&self.path, to);
    }

    fn at(git_dir: &Path) -> Self {
        let n = NEXT_INDEX.fetch_add(1, Ordering::Relaxed);
        let name = format!("ovra-index-{}-{n}", std::process::id());
        Self {
            path: git_dir.join(name),
        }
    }
}

impl Drop for TempIndex {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        let mut lock = self.path.clone().into_os_string();
        lock.push(".lock");
        let _ = std::fs::remove_file(lock);
    }
}

/// Where a working tree's repository files are.
#[derive(Debug, Clone)]
pub(crate) struct Dirs {
    /// The worktree's own git directory (index, HEAD, Ovra's cache).
    pub(crate) git_dir: PathBuf,
    /// The root of the working tree.
    pub(crate) top: PathBuf,
    /// The git directory all worktrees share (`info/exclude` is there).
    pub(crate) common: PathBuf,
    /// `dir` relative to `top`: `""` or ending in `/`.
    pub(crate) prefix: String,
}

fn known() -> MutexGuard<'static, HashMap<PathBuf, Dirs>> {
    static KNOWN: OnceLock<Mutex<HashMap<PathBuf, Dirs>>> = OnceLock::new();
    KNOWN
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// The repository folders of `dir`, asked of git once per directory: every
/// git process costs tens of milliseconds on Windows. `NotFound` when `dir`
/// is not in a git repository.
pub(crate) fn dirs(dir: &Path) -> Result<Dirs> {
    if let Some(dirs) = known().get(dir).filter(|d| d.git_dir.is_dir()) {
        return Ok(dirs.clone());
    }
    // English messages, to tell "not a repository" from other failures;
    // `rev-parse` runs no hooks or filters the locale could matter to.
    let out = Git::new(dir, "rev-parse")
        .args(["--absolute-git-dir", "--show-toplevel"])
        .args([
            "--path-format=absolute",
            "--git-common-dir",
            "--show-prefix",
        ])
        .env("LC_ALL", "C")
        .output()?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        if stderr.contains("not a git repository") {
            return Err(ProtocolError::new(
                ErrorCode::NotFound,
                "not a git repository",
            ));
        }
        return Err(internal(format!("git rev-parse: {}", stderr.trim())));
    }
    let out = String::from_utf8_lossy(&out.stdout);
    let mut lines = out.trim().lines();
    let (Some(git_dir), Some(top), Some(common)) = (lines.next(), lines.next(), lines.next())
    else {
        return Err(internal("git rev-parse printed too little"));
    };
    let dirs = Dirs {
        git_dir: PathBuf::from(git_dir),
        top: PathBuf::from(top),
        common: PathBuf::from(common),
        prefix: lines.next().unwrap_or_default().to_owned(),
    };
    known().insert(dir.to_path_buf(), dirs.clone());
    Ok(dirs)
}

/// Forgets what [`dirs`] knows of `dir`, for a worktree that goes away.
pub(crate) fn forget(dir: &Path) {
    known().remove(dir);
}

/// Ovra's own index of the working tree, in the git directory of each
/// worktree. Kept between snapshots so git's file stats cover untracked
/// files too, and only files changed since are hashed again.
const CACHE: &str = "ovra-index";

/// Caches that running code or checks writes beside the sources, which no
/// project keeps: an agent that ran `pytest` must not hand the person its
/// `__pycache__` even where `.gitignore` does not name it. Files the
/// project tracks there stay as the real index has them.
const BY_PRODUCTS: &[&str] = &["__pycache__", ".pytest_cache", ".mypy_cache", ".ruff_cache"];

/// Whether `path`, from the top, is in a [`BY_PRODUCTS`] folder or is
/// compiled Python.
fn by_product(path: &str) -> bool {
    let mut folders = path.split('/').rev().skip(1);
    path.ends_with(".pyc") || folders.any(|f| BY_PRODUCTS.contains(&f))
}

/// The tree of everything in the working tree of `dir`: tracked files as
/// they are on disk, untracked files that are not ignored or
/// [`BY_PRODUCTS`], deletions.
pub(crate) fn working_tree(dir: &Path) -> Result<String> {
    let dirs = dirs(dir)?;
    let (git_dir, real) = (&dirs.git_dir, dirs.git_dir.join("index"));
    let cache = git_dir.join(CACHE);
    // The first time, the real index has the stats of the tracked files.
    let cached = std::fs::metadata(&cache).and_then(|m| m.modified()).ok();
    let index = TempIndex::copy_of(git_dir, if cached.is_some() { &cache } else { &real })?;
    let start = checksum(&index.path);
    // Without a pathspec `add --all` covers the whole working tree.
    let added = Git::new(dir, "add")
        .args(["--all", "--verbose"])
        .index(&index)
        .run()?;
    // Files this index once added can only have become ignored if an
    // ignore file changed since: one in the tree (`add` lists it) or
    // `info/exclude`. A global excludes file is not watched.
    let rules_changed = String::from_utf8_lossy(&added)
        .lines()
        .any(|line| line.contains(".gitignore"))
        || std::fs::metadata(dirs.common.join("info").join("exclude"))
            .and_then(|m| m.modified())
            .is_ok_and(|exclude| cached.is_some_and(|cached| exclude >= cached));
    if cached.is_some() && rules_changed {
        forget_untracked(dir, &index, &["--ignored", "--exclude-standard"])?;
    }
    // The index we keep never holds them, so `add` names them each time,
    // from the top.
    let added = String::from_utf8_lossy(&added);
    let by_products: Vec<&str> = added
        .lines()
        .filter_map(|line| line.strip_prefix("add '")?.strip_suffix('\''))
        .filter(|path| by_product(path))
        .collect();
    if !by_products.is_empty() {
        let paths: Vec<&str> = std::iter::once("--").chain(by_products).collect();
        forget_untracked(dir, &index, &paths)?;
    }
    // `add` printed nothing: no entry of the index changed, only file
    // stats, so the tree is the one written from this same index before.
    let same = added.is_empty() && !(cached.is_some() && rules_changed);
    let reused = same.then(|| looked(&cache, start.as_ref())).flatten();
    let written = reused.is_none();
    let tree = match reused {
        Some(tree) => tree,
        None => Git::new(dir, "write-tree").index(&index).text()?,
    };
    remember_look(&cache, &index.path, &tree, written);
    index.keep_as(&cache);
    Ok(tree)
}

/// The tree last written from each kept index, by the index's checksum.
/// A tree object nothing refers to may be pruned by `git gc` after two
/// weeks, so one is reused only while it is young.
struct Looked {
    checksum: [u8; 32],
    tree: String,
    written: Instant,
}

const REUSE_TREE: Duration = Duration::from_secs(5 * 60);

fn looks() -> MutexGuard<'static, HashMap<PathBuf, Looked>> {
    static LOOKS: OnceLock<Mutex<HashMap<PathBuf, Looked>>> = OnceLock::new();
    LOOKS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// The end of an index file, which holds its checksum: two index files
/// that end the same hold the same entries. `None` without one: an index
/// git wrote with `index.skipHash` ends in zeros.
fn checksum(index: &Path) -> Option<[u8; 32]> {
    use std::io::{Seek, SeekFrom};
    let mut file = std::fs::File::open(index).ok()?;
    file.seek(SeekFrom::End(-32)).ok()?;
    let mut end = [0; 32];
    file.read_exact(&mut end).ok()?;
    (end[12..] != [0; 20]).then_some(end)
}

/// The tree written from the index `start` is the checksum of, if known.
fn looked(cache: &Path, start: Option<&[u8; 32]>) -> Option<String> {
    let start = start?;
    let looks = looks();
    let last = looks.get(cache)?;
    (&last.checksum == start && last.written.elapsed() < REUSE_TREE).then(|| last.tree.clone())
}

/// Notes `tree` as the tree of `index`, about to be kept as `cache`;
/// `written` when git wrote it just now.
fn remember_look(cache: &Path, index: &Path, tree: &str, written: bool) {
    let mut looks = looks();
    let Some(checksum) = checksum(index) else {
        looks.remove(cache);
        return;
    };
    let written = match looks.get(cache) {
        Some(last) if !written && last.tree == tree => last.written,
        _ => Instant::now(),
    };
    looks.insert(
        cache.to_path_buf(),
        Looked {
            checksum,
            tree: tree.to_owned(),
            written,
        },
    );
}

/// Drops from `index` the files `ls-files` lists with `which`, unless the
/// real index tracks them: files `add --all` once added that are ignored
/// now, and by-products `add` named.
fn forget_untracked(dir: &Path, index: &TempIndex, which: &[&str]) -> Result<()> {
    // From the top: `ls-files` only lists the folder it runs in.
    let top = dirs(dir)?.top;
    let ignored = |index: Option<&TempIndex>| -> Result<Vec<u8>> {
        let mut git = Git::new(&top, "ls-files")
            .args(["-z", "--cached"])
            .args(which.iter().copied());
        if let Some(index) = index {
            git = git.index(index);
        }
        git.run()
    };
    let ours = ignored(Some(index))?;
    if ours.is_empty() {
        return Ok(());
    }
    let tracked = ignored(None)?;
    let tracked: std::collections::BTreeSet<String> = fields(&tracked).collect();
    let mut stale = Vec::new();
    for path in fields(&ours).filter(|p| !tracked.contains(p)) {
        stale.extend_from_slice(path.as_bytes());
        stale.push(0);
    }
    if !stale.is_empty() {
        Git::new(&top, "update-index")
            .args(["-z", "--force-remove", "--stdin"])
            .index(index)
            .input(stale)
            .run()?;
    }
    Ok(())
}

/// The git commands made to run in each folder, in order; for tests that
/// count them.
#[cfg(test)]
pub(crate) fn ran() -> MutexGuard<'static, HashMap<PathBuf, Vec<String>>> {
    static RAN: OnceLock<Mutex<HashMap<PathBuf, Vec<String>>>> = OnceLock::new();
    RAN.get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_the_number_only() {
        assert_eq!(super::version_of("git version 2.47.1\n"), "2.47.1");
        assert_eq!(
            super::version_of("git version 2.39.3 (Apple Git-145)\n"),
            "2.39.3"
        );
        assert_eq!(
            super::version_of("git version 2.45.2.windows.1"),
            "2.45.2.windows.1"
        );
    }

    #[test]
    fn the_installed_git_has_a_version() {
        let version = super::installed_version().ok().flatten();
        assert!(version.is_some_and(|v| v.starts_with('2')));
    }

    use super::*;

    /// Where hook-less calls look for hooks: no folder at all, or an empty
    /// one this process made.
    #[test]
    fn hooks_are_looked_for_where_there_are_none() {
        let git = Git::without_hooks(Path::new("."), "update-ref");
        let args: Vec<_> = git.command.get_args().collect();
        let at = args
            .iter()
            .position(|a| a.to_string_lossy().starts_with("core.hooksPath="));
        let arg = at
            .map(|i| args[i].to_string_lossy().into_owned())
            .unwrap_or_default();
        let dir = arg.trim_start_matches("core.hooksPath=");
        #[cfg(not(windows))]
        assert_eq!(dir, "/dev/null");
        #[cfg(windows)]
        {
            assert!(Path::new(dir).is_absolute(), "{dir}");
            let entries = std::fs::read_dir(dir).map(|d| d.count()).ok();
            assert_eq!(entries, Some(0));
            assert_eq!(empty_dir(), dir);
        }
    }

    #[test]
    fn a_git_removed_since_it_was_found_is_looked_for_again() {
        let dir = std::env::temp_dir().join(format!("ovra-git-gone-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
        let old = dir.join("git-2.47.0");
        std::fs::write(&old, "").unwrap_or_else(|e| panic!("{e}"));
        let mut slot = None;
        assert_eq!(cached(&mut slot, || old.clone()), old);
        assert_eq!(cached(&mut slot, || unreachable!()), old);
        // `brew upgrade git` removed the versioned folder.
        std::fs::remove_file(&old).unwrap_or_else(|e| panic!("{e}"));
        let new = dir.join("git-2.47.1");
        assert_eq!(cached(&mut slot, || new.clone()), new);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn git_that_cannot_start_says_why_in_words() {
        let gone = std::env::temp_dir().join("ovra-no-such-folder-for-git");
        let err = Git::new(&gone, "status").output().err();
        let text = err.map(|e| e.message).unwrap_or_default();
        assert_eq!(text, format!("The folder {} is missing.", gone.display()));
        let mut command = Command::new("ovra-no-such-git");
        command.current_dir(std::env::temp_dir());
        let e = std::io::Error::from(std::io::ErrorKind::NotFound);
        assert_eq!(
            not_started(&command, &e).message,
            "Git was not found on this computer."
        );
    }

    #[test]
    fn git_and_the_filters_it_runs_get_the_login_shells_path() {
        // Each test runs in its own process (nextest), so this stays here.
        // `git-lfs` from Homebrew is found only on the login shell's PATH;
        // an empty entry or `.` would find an agent's `gpg` in the work dir.
        let abs = std::env::temp_dir();
        let login = std::env::join_paths([abs.as_path(), Path::new(""), Path::new(".")])
            .unwrap_or_else(|e| panic!("{e}"));
        ovra_services::child_path::set_login(login);
        let git = Git::new(Path::new("."), "status");
        let path = git
            .command
            .get_envs()
            .find(|(name, _)| *name == "PATH")
            .and_then(|(_, value)| value);
        assert_eq!(path, Some(abs.as_os_str()));
    }
}
