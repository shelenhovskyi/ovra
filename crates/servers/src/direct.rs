//! Servers and setup steps without pods, for Windows, which has no sandbox
//! for them yet and no Unix sockets to drive a pod over
//! (`docs/specs/auto-level.md`, default 7): as on a Mac with its sandbox
//! off, the core starts them only for the person and agents at Full
//! access, each runs as the person's own terminal would, in its work dir,
//! and listens on this computer's loopback. Its whole process tree ends
//! with a stop.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use ovra_services::protocol::servers::{ServerId, ServerStatus};
use ovra_services::protocol::{ErrorCode, ProtocolError};
use ovra_services::{
    CommandLine, DevServerSpec, PodConn, PodSpec, Result, ServerSink, SetupEnd, SetupSink,
    SetupStep,
};
use tokio::io::{
    AsyncBufReadExt as _, AsyncRead, AsyncReadExt as _, AsyncWriteExt as _, BufReader,
};
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::sync::{Notify, watch};

use crate::ready::{Next, Readiness};

/// How often a starting server's port is tried.
const POLL: Duration = Duration::from_millis(100);
/// How long one readiness request over HTTP may take.
const ASK_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Default)]
pub(crate) struct Direct {
    state: Arc<Mutex<State>>,
    /// Bumped whenever a server ends, for [`Direct::ended`].
    changed: Arc<watch::Sender<u64>>,
}

#[derive(Debug, Default)]
struct State {
    servers: BTreeMap<ServerId, Running>,
    /// Work dirs whose setup steps run: one setup at a time each, as in a pod.
    setups: BTreeSet<PathBuf>,
}

#[derive(Debug)]
struct Running {
    work_dir: PathBuf,
    port: u16,
    generation: u64,
    /// Wakes its task with the grace a stop gives.
    stop: Arc<Notify>,
    grace: Arc<Mutex<Duration>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn unavailable(message: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::Unavailable, message)
}

/// Only what the core asks to run without a sandbox (`PodSpec::unsandboxed`).
fn may_run(pod: &PodSpec) -> Result<()> {
    if pod.unsandboxed {
        Ok(())
    } else {
        Err(unavailable(
            "servers here run only without a sandbox, as the person's own would",
        ))
    }
}

impl Direct {
    pub(crate) fn start(
        &self,
        pod: &PodSpec,
        server: DevServerSpec,
        sink: Arc<dyn ServerSink>,
    ) -> Result<()> {
        may_run(pod)?;
        let runtime = tokio::runtime::Handle::try_current()
            .map_err(|e| ProtocolError::new(ErrorCode::Internal, e.to_string()))?;
        let mut state = lock(&self.state);
        if state.servers.contains_key(&server.id) {
            let message = format!("server {} is running", server.id.0);
            return Err(ProtocolError::new(ErrorCode::Conflict, message));
        }
        if state.servers.values().any(|s| s.port == server.port) {
            let message = format!("port {} is taken by another server", server.port);
            return Err(ProtocolError::new(ErrorCode::Conflict, message));
        }
        // Another program on the port would answer in the server's place.
        if std::net::TcpListener::bind(("127.0.0.1", server.port)).is_err() {
            let message = format!("port {} is used by another program", server.port);
            return Err(ProtocolError::new(ErrorCode::Conflict, message));
        }
        let child = spawn(&server.line).map_err(|e| {
            ProtocolError::new(
                ErrorCode::BadRequest,
                format!("could not start {}: {e}", server.line.program.display()),
            )
        })?;
        let running = Running {
            work_dir: pod.work_dir.clone(),
            port: server.port,
            generation: server.generation,
            stop: Arc::new(Notify::new()),
            grace: Arc::new(Mutex::new(Duration::ZERO)),
        };
        let (stop, grace) = (running.stop.clone(), running.grace.clone());
        state.servers.insert(server.id.clone(), running);
        let ended = Ended {
            state: self.state.clone(),
            changed: self.changed.clone(),
            id: server.id.clone(),
            generation: server.generation,
        };
        runtime.spawn(serve(child, server, sink, stop, grace, ended));
        Ok(())
    }

    pub(crate) fn stop(&self, id: &ServerId, grace: Duration) {
        if let Some(running) = lock(&self.state).servers.get(id) {
            *lock(&running.grace) = grace;
            running.stop.notify_one();
        }
    }

    pub(crate) async fn connect(&self, work_dir: PathBuf, port: u16) -> Result<PodConn> {
        let known = lock(&self.state)
            .servers
            .values()
            .any(|s| s.work_dir == work_dir && s.port == port);
        if !known {
            let message = format!("no server on port {port} in this work dir");
            return Err(ProtocolError::new(ErrorCode::NotFound, message));
        }
        let stream = TcpStream::connect(("127.0.0.1", port))
            .await
            .map_err(|e| unavailable(&format!("port {port} does not answer: {e}")))?;
        Ok(Box::new(stream))
    }

    /// Runs `steps` one after another, each in its own line's folder, killed with
    /// its process tree after its timeout; dropping the future kills the
    /// running step's tree.
    pub(crate) async fn setup(
        &self,
        pod: PodSpec,
        steps: Vec<SetupStep>,
        sink: Arc<dyn SetupSink>,
    ) -> Result<SetupEnd> {
        may_run(&pod)?;
        if !lock(&self.state).setups.insert(pod.work_dir.clone()) {
            let message = "setup is already running in this work dir";
            return Err(ProtocolError::new(ErrorCode::Conflict, message));
        }
        let _setting_up = SettingUp {
            state: self.state.clone(),
            changed: self.changed.clone(),
            work_dir: pod.work_dir.clone(),
        };
        for (index, step) in steps.into_iter().enumerate() {
            sink.step(index);
            let line = step.line;
            let failed = |reason: String| SetupEnd::Failed {
                step: index,
                code: None,
                reason: Some(reason),
            };
            let child = match spawn(&line) {
                Ok(child) => child,
                Err(e) => {
                    return Ok(failed(format!(
                        "could not start {}: {e}",
                        line.program.display()
                    )));
                }
            };
            let mut tree = Tree::new(child);
            let lines = output(&mut tree.child, {
                let sink = sink.clone();
                move |line| sink.output(index, vec![line])
            });
            let run = async {
                let (status, ()) = tokio::join!(tree.child.wait(), lines);
                status
            };
            match tokio::time::timeout(step.timeout, run).await {
                Err(_) => {
                    tree.end(true).await;
                    tree.armed = false;
                    return Ok(SetupEnd::TimedOut { step: index });
                }
                Ok(Ok(status)) if status.success() => {}
                Ok(Ok(status)) => {
                    return Ok(SetupEnd::Failed {
                        step: index,
                        code: status.code(),
                        reason: None,
                    });
                }
                Ok(Err(e)) => return Ok(failed(e.to_string())),
            }
            // It ended well: what it left running is meant to stay.
            tree.armed = false;
        }
        Ok(SetupEnd::Done)
    }

    /// Waits until no server or setup of `work_dir` runs.
    pub(crate) async fn ended(&self, work_dir: PathBuf) {
        let mut changed = self.changed.subscribe();
        loop {
            let runs = {
                let state = lock(&self.state);
                state.setups.contains(&work_dir)
                    || state.servers.values().any(|s| s.work_dir == work_dir)
            };
            if !runs || changed.changed().await.is_err() {
                return;
            }
        }
    }
}

/// Ends a work dir's setup, however it ends.
struct SettingUp {
    state: Arc<Mutex<State>>,
    changed: Arc<watch::Sender<u64>>,
    work_dir: PathBuf,
}

impl Drop for SettingUp {
    fn drop(&mut self) {
        lock(&self.state).setups.remove(&self.work_dir);
        self.changed.send_modify(|n| *n += 1);
    }
}

/// Takes a server out of the list once its task ends, however it ends.
struct Ended {
    state: Arc<Mutex<State>>,
    changed: Arc<watch::Sender<u64>>,
    id: ServerId,
    generation: u64,
}

impl Drop for Ended {
    fn drop(&mut self) {
        let mut state = lock(&self.state);
        if state
            .servers
            .get(&self.id)
            .is_some_and(|s| s.generation == self.generation)
        {
            state.servers.remove(&self.id);
        }
        drop(state);
        self.changed.send_modify(|n| *n += 1);
    }
}

/// Runs one server to its end: its output and readiness to `sink`, a stop
/// as a polite end of its tree, then a forced one after the grace.
async fn serve(
    child: Child,
    server: DevServerSpec,
    sink: Arc<dyn ServerSink>,
    stop: Arc<Notify>,
    grace: Arc<Mutex<Duration>>,
    ended: Ended,
) {
    let mut tree = Tree::new(child);
    let ready = Arc::new(Mutex::new(Readiness::new(server.ready.as_ref())));
    let report = |next: Next, sink: &Arc<dyn ServerSink>, server: &DevServerSpec| {
        if next == Next::Ready {
            sink.status(&server.id, server.generation, ServerStatus::Ready);
        }
    };
    let lines = output(&mut tree.child, {
        let (sink, server, ready) = (sink.clone(), server.clone(), ready.clone());
        move |line| {
            let next = lock(&ready).line(&line);
            sink.output(&server.id, server.generation, vec![line]);
            report(next, &sink, &server);
        }
    });
    let watch_port = async {
        while TcpStream::connect(("127.0.0.1", server.port))
            .await
            .is_err()
        {
            tokio::time::sleep(POLL).await;
        }
        let next = lock(&ready).listening();
        if let Next::AskHttp(path) = next {
            while !answers(server.port, &path).await {
                tokio::time::sleep(POLL).await;
            }
            let next = lock(&ready).answered();
            report(next, &sink, &server);
        } else {
            report(next, &sink, &server);
        }
        std::future::pending::<()>().await;
    };
    let status = tokio::select! {
        (status, ()) = async { tokio::join!(tree.child.wait(), lines) } => status,
        () = watch_port => unreachable!("waits forever once ready"),
        () = stop.notified() => {
            sink.status(&server.id, server.generation, ServerStatus::Stopping);
            tree.end(false).await;
            let grace = *lock(&grace);
            match tokio::time::timeout(grace, tree.child.wait()).await {
                Ok(status) => status,
                Err(_) => {
                    tree.end(true).await;
                    tree.child.wait().await
                }
            }
        }
    };
    // Whatever it started may still run in its group. On Windows a tree
    // whose root ended is out of reach, and its pid may be another's now.
    #[cfg(unix)]
    tree.kill_now(true);
    tree.armed = false;
    let end = match status {
        Ok(status) => ServerStatus::Exited {
            code: status.code(),
        },
        Err(e) => ServerStatus::Failed {
            reason: e.to_string(),
        },
    };
    // Out of the list before its end is told: a restart starts it again at once.
    drop(ended);
    sink.status(&server.id, server.generation, end);
}

/// Whether `path` on `port` answers HTTP at all.
async fn answers(port: u16, path: &str) -> bool {
    let ask = async {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.ok()?;
        let request =
            format!("GET {path} HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).await.ok()?;
        let mut head = [0u8; 5];
        stream.read_exact(&mut head).await.ok()?;
        Some(&head == b"HTTP/")
    };
    tokio::time::timeout(ASK_TIMEOUT, ask)
        .await
        .ok()
        .flatten()
        .unwrap_or(false)
}

/// Reads `child`'s stdout and stderr line by line into `each`, until both
/// close.
fn output<F: Fn(String) + Send + Sync + 'static>(
    child: &mut Child,
    each: F,
) -> impl Future<Output = ()> + use<F> {
    let each = Arc::new(each);
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let read = |pipe: Option<Box<dyn AsyncRead + Send + Unpin>>| {
        let each = each.clone();
        async move {
            let Some(pipe) = pipe else { return };
            let mut lines = BufReader::new(pipe).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                each(line);
            }
        }
    };
    let out = read(stdout.map(|p| Box::new(p) as Box<dyn AsyncRead + Send + Unpin>));
    let err = read(stderr.map(|p| Box::new(p) as Box<dyn AsyncRead + Send + Unpin>));
    async move {
        tokio::join!(out, err);
    }
}

/// Starts `line` with its output piped, as the person's own terminal would:
/// its program found on `PATH` as the terminal finds it, but only in
/// absolute folders and never in the work dir.
fn spawn(line: &CommandLine) -> std::io::Result<Child> {
    let mut env = vec![(
        OsString::from("PATH"),
        Some(ovra_services::child_path::absolute(std::env::var_os(
            "PATH",
        ))),
    )];
    if cfg!(windows) {
        // cmd.exe (every `pnpm.cmd`) would look in the work dir first.
        env.push((
            "NoDefaultCurrentDirectoryInExePath".into(),
            Some("1".into()),
        ));
    }
    env.extend(line.env.iter().cloned());
    let path = env
        .iter()
        .rev()
        .find(|(name, _)| name.eq_ignore_ascii_case("PATH"))
        .and_then(|(_, value)| value.clone());
    // Windows' own `cmd.exe` (`%ComSpec%`), never one earlier on `PATH`.
    #[cfg(windows)]
    let program = if line.program == Path::new("cmd.exe") {
        system32("cmd.exe")
    } else {
        resolve(line, path.as_deref(), &extensions())?
    };
    #[cfg(not(windows))]
    let program = resolve(line, path.as_deref(), &extensions())?;
    let mut command = Command::new(&program);
    match as_written(&program, &line.args) {
        #[cfg(windows)]
        Some(rest) => {
            // `/s` takes what is between the outer quotes as written.
            command.args(&line.args[..3]);
            let mut quoted = OsString::from("\"");
            quoted.push(rest);
            quoted.push("\"");
            command.raw_arg(quoted);
        }
        _ => {
            command.args(&line.args);
        }
    }
    command
        .current_dir(&line.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    for (name, value) in env {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    #[cfg(unix)]
    command.process_group(0);
    command.spawn()
}

/// The command line `cmd.exe /d /s /c <rest>` (the person's `!` command on
/// Windows) passes on as written: `cmd` reads its own command line, not
/// arguments quoted for other programs.
fn as_written<'a>(program: &Path, args: &'a [OsString]) -> Option<&'a std::ffi::OsStr> {
    let cmd = program
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("cmd.exe"));
    match args {
        [d, s, c, rest] if cmd && d == "/d" && s == "/s" && c == "/c" => Some(rest),
        _ => None,
    }
}

/// What a bare program name may end in: `PATHEXT` on Windows (`pnpm` is
/// `pnpm.cmd` there), nothing else elsewhere.
fn extensions() -> Vec<OsString> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
    pathext
        .split(';')
        .filter(|e| !e.is_empty())
        .map(OsString::from)
        .collect()
}

/// The file `line.program` names: itself when absolute, in `line.cwd` when
/// it has folders (`./dev.cmd`, `node_modules/.bin/vite`), else the first
/// match in the absolute folders of `path`, trying it as written and then
/// with each of `extensions`.
fn resolve(
    line: &CommandLine,
    path: Option<&std::ffi::OsStr>,
    extensions: &[OsString],
) -> std::io::Result<PathBuf> {
    let program = &line.program;
    if program.is_absolute() {
        return Ok(program.clone());
    }
    if program.components().count() != 1 {
        return Ok(line.cwd.join(program));
    }
    let as_written = OsString::new();
    let tries: Vec<&OsString> = std::iter::once(&as_written)
        .filter(|_| program.extension().is_some() || extensions.is_empty())
        .chain(extensions)
        .collect();
    path.into_iter()
        .flat_map(std::env::split_paths)
        .filter(|dir| dir.is_absolute())
        .find_map(|dir| {
            tries.iter().find_map(|ext| {
                let mut name = program.as_os_str().to_owned();
                name.push(ext);
                let file = dir.join(name);
                file.is_file().then_some(file)
            })
        })
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("{} is not on PATH", program.display()),
            )
        })
}

/// A process and everything it started, ended together. On Unix it is the
/// process group (its id cannot be reused while a member lives); on
/// Windows `taskkill /T` by pid, only while the child is not reaped, so its
/// handle is open and the pid is still its own.
struct Tree {
    child: Child,
    #[cfg_attr(not(unix), allow(dead_code))]
    group: Option<u32>,
    /// Whether a drop ends it.
    armed: bool,
}

impl Tree {
    fn new(child: Child) -> Self {
        Self {
            group: child.id(),
            child,
            armed: true,
        }
    }

    /// Asks the tree to end, or with `force` ends it; waits for `taskkill`
    /// on Windows without holding up a runtime thread.
    async fn end(&mut self, force: bool) {
        #[cfg(windows)]
        if let Some(taskkill) = self.taskkill(force) {
            let _ = tokio::process::Command::from(taskkill).status().await;
        }
        #[cfg(unix)]
        self.kill_now(force);
    }

    /// As [`Tree::end`], blocking.
    fn kill_now(&mut self, force: bool) {
        #[cfg(windows)]
        if let Some(mut taskkill) = self.taskkill(force) {
            let _ = taskkill.status();
        }
        #[cfg(unix)]
        if let Some(pid) = self.group {
            use rustix::process::{Pid, Signal, kill_process_group};
            let signal = if force { Signal::KILL } else { Signal::TERM };
            if let Some(group) = i32::try_from(pid).ok().and_then(Pid::from_raw) {
                let _ = kill_process_group(group, signal);
            }
        }
    }

    /// `taskkill` for the tree while its root runs, by its full path: one
    /// in the work dir must not answer. `None` once the root ended: its
    /// handle is closed then, and its pid may be another process's.
    #[cfg(windows)]
    fn taskkill(&mut self, force: bool) -> Option<std::process::Command> {
        if !matches!(self.child.try_wait(), Ok(None)) {
            return None;
        }
        let pid = self.child.id()?;
        let mut taskkill = std::process::Command::new(system32("taskkill.exe"));
        taskkill.args(["/PID", &pid.to_string(), "/T"]);
        if force {
            taskkill.arg("/F");
        }
        taskkill
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        Some(taskkill)
    }
}

/// A program of Windows' own.
#[cfg(windows)]
fn system32(name: &str) -> PathBuf {
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    Path::new(&system).join("System32").join(name)
}

impl Drop for Tree {
    /// A dropped step or server leaves nothing of its own running. Blocking
    /// on purpose: only a cancelled setup or server gets here.
    fn drop(&mut self) {
        if self.armed {
            self.kill_now(true);
        }
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use std::time::Instant;

    use super::*;

    fn pod(dir: &Path) -> PodSpec {
        PodSpec {
            project: ovra_services::protocol::projects::ProjectId("p".into()),
            work_dir: dir.to_owned(),
            profile: ovra_services::SandboxProfile {
                more_work_dirs: Vec::new(),
                kind: ovra_services::ProfileKind::Pod,
                agent_state: None,
                project: None,
                work_env: None,
                grants: Vec::new(),
                work_dir: dir.to_owned(),
                work_dir_read_only: false,
                drafts: false,
                read: Vec::new(),
                write: Vec::new(),
                expose: Vec::new(),
                forward: Vec::new(),
                network: ovra_services::ProfileNetwork::Blocked,
            },
            unsandboxed: true,
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_slow_steps_whole_tree_ends_at_its_timeout() {
        let dir = std::env::temp_dir();
        // A cmd.exe under a name no other program has, started by cmd.exe by
        // its whole path (steps never look in the work dir), waiting on a
        // signal that never comes.
        let id = rand::random::<u64>();
        let image = format!("ovra-wait-{id:016x}.exe");
        std::fs::copy(system32("cmd.exe"), dir.join(&image)).expect("test setup");
        let began = Instant::now();
        // Its messages live beside it, one folder per language (`en-US`): a copy without them exits at once.
        let languages = std::fs::read_dir(system32("")).expect("system32").flatten();
        for entry in languages.filter(|e| e.file_name().to_string_lossy().contains('-')) {
            let mui = entry.path().join("cmd.exe.mui");
            if mui.is_file() {
                let lang = dir.join(entry.file_name());
                std::fs::create_dir_all(&lang).expect("test setup");
                std::fs::copy(&mui, lang.join(format!("{image}.mui"))).expect("test setup");
            }
        }
        let line = CommandLine {
            program: system32("cmd.exe"),
            args: vec![
                "/c".into(),
                format!(
                    "{} /d /c waitfor /t 30 ovranever{id:016x}",
                    dir.join(&image).display()
                )
                .into(),
            ],
            env: Vec::new(),
            cwd: dir.clone(),
        };
        let steps = vec![SetupStep {
            line,
            timeout: Duration::from_millis(500),
        }];
        eprintln!("ready after {:?}", began.elapsed());
        let lines = Arc::new(Lines::default());
        // Within the test's 3 s: a step that ends late says so rather than being killed.
        // On a task of its own, so a setup that blocks its thread cannot hold the timeout too.
        let pod = pod(&dir);
        let sink = lines.clone();
        let run = tokio::spawn(async move { Direct::default().setup(pod, steps, sink).await });
        let end = tokio::time::timeout(Duration::from_millis(1500), run)
            .await
            .map(|joined| joined.expect("setup panicked"))
            .unwrap_or_else(|_| {
                panic!(
                    "setup went on after its step's timeout: {:?}",
                    lock(&lines.0)
                )
            });
        assert_eq!(
            end.expect("ran"),
            SetupEnd::TimedOut { step: 0 },
            "{:?}",
            lock(&lines.0)
        );
        eprintln!("setup ended after {:?}", began.elapsed());
        // A running program's file cannot be removed on Windows: gone, no copy runs.
        let start = Instant::now();
        while std::fs::remove_file(dir.join(&image)).is_err() {
            assert!(
                start.elapsed() < Duration::from_secs(1),
                "it outlived its step"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    #[derive(Debug, Default)]
    struct Lines(Mutex<Vec<String>>);

    impl SetupSink for Lines {
        fn step(&self, _: usize) {}
        fn output(&self, _: usize, lines: Vec<String>) {
            lock(&self.0).extend(lines);
        }
    }

    #[tokio::test]
    async fn the_persons_command_reaches_cmd_as_written() {
        let dir = std::env::temp_dir();
        let line = CommandLine {
            program: "cmd.exe".into(),
            args: ["/d", "/s", "/c", "echo \"a  b\" & echo c"]
                .iter()
                .map(OsString::from)
                .collect(),
            env: Vec::new(),
            cwd: dir.clone(),
        };
        let steps = vec![SetupStep {
            line,
            timeout: Duration::from_secs(2),
        }];
        let lines = Arc::new(Lines::default());
        let end = Direct::default()
            .setup(pod(&dir), steps, lines.clone())
            .await;
        assert_eq!(end.expect("ran"), SetupEnd::Done);
        let seen: Vec<String> = lock(&lines.0)
            .iter()
            .map(|l| l.trim_end().to_owned())
            .collect();
        assert_eq!(seen, ["\"a  b\"", "c"]);
    }

    #[tokio::test]
    async fn an_ended_root_is_never_killed_by_its_pid() {
        let mut command = Command::new(system32("cmd.exe"));
        command.args(["/c", "exit 0"]);
        let mut tree = Tree::new(command.spawn().expect("test setup"));
        tree.child.wait().await.expect("test setup");
        assert!(tree.taskkill(true).is_none());
        tree.armed = false;
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::Instant;

    use ovra_services::protocol::projects::ProjectId;
    use ovra_services::{ProfileKind, ProfileNetwork, SandboxProfile};

    use super::*;

    #[derive(Debug, Default)]
    struct Seen {
        lines: Mutex<Vec<String>>,
        statuses: Mutex<Vec<ServerStatus>>,
        steps: Mutex<Vec<usize>>,
    }

    impl ServerSink for Seen {
        fn output(&self, _: &ServerId, _: u64, lines: Vec<String>) {
            lock(&self.lines).extend(lines);
        }
        fn status(&self, _: &ServerId, _: u64, status: ServerStatus) {
            lock(&self.statuses).push(status);
        }
    }

    impl SetupSink for Seen {
        fn step(&self, index: usize) {
            lock(&self.steps).push(index);
        }
        fn output(&self, _: usize, lines: Vec<String>) {
            lock(&self.lines).extend(lines);
        }
    }

    fn pod(dir: &Path, unsandboxed: bool) -> PodSpec {
        PodSpec {
            project: ProjectId("p".into()),
            work_dir: dir.to_owned(),
            profile: SandboxProfile {
                more_work_dirs: Vec::new(),
                kind: ProfileKind::Pod,
                agent_state: None,
                project: None,
                work_env: None,
                grants: Vec::new(),
                work_dir: dir.to_owned(),
                work_dir_read_only: false,
                drafts: false,
                read: Vec::new(),
                write: Vec::new(),
                expose: Vec::new(),
                forward: Vec::new(),
                network: ProfileNetwork::Blocked,
            },
            unsandboxed,
        }
    }

    fn sh(dir: &Path, script: &str) -> CommandLine {
        CommandLine {
            program: "sh".into(),
            args: vec!["-c".into(), script.into()],
            env: Vec::new(),
            cwd: dir.to_owned(),
        }
    }

    fn server(dir: &Path, port: u16, script: &str) -> DevServerSpec {
        DevServerSpec {
            id: ServerId("web".into()),
            generation: 1,
            line: sh(dir, script),
            port,
            ready: None,
        }
    }

    /// Waits until `done` holds, for at most two seconds.
    async fn until(mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(2), "never happened");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    #[tokio::test]
    async fn only_what_the_core_runs_without_a_sandbox_starts() {
        let dir = tempfile::tempdir().expect("test setup");
        let direct = Direct::default();
        let sink = Arc::new(Seen::default());
        let err = direct
            .start(
                &pod(dir.path(), false),
                server(dir.path(), 1, "true"),
                sink.clone(),
            )
            .expect_err("refused");
        assert_eq!(err.code, ErrorCode::Unavailable);
        let steps = vec![SetupStep {
            line: sh(dir.path(), "touch made"),
            timeout: Duration::from_secs(1),
        }];
        assert!(
            direct
                .setup(pod(dir.path(), false), steps, sink)
                .await
                .is_err()
        );
        assert!(!dir.path().join("made").exists());
    }

    #[tokio::test]
    async fn a_server_is_ready_when_its_port_answers_and_a_stop_ends_its_tree() {
        let dir = tempfile::tempdir().expect("test setup");
        let port = free_port();
        let direct = Direct::default();
        let sink = Arc::new(Seen::default());
        // A child of the server, which a stop must end too.
        let script = "echo up; sleep 30 & echo $! > child; wait";
        direct
            .start(
                &pod(dir.path(), true),
                server(dir.path(), port, script),
                sink.clone(),
            )
            .expect("test setup");
        // The test listens in the server's place: the port answering is what counts.
        let _listener = std::net::TcpListener::bind(("127.0.0.1", port)).expect("test setup");
        until(|| lock(&sink.statuses).contains(&ServerStatus::Ready)).await;
        until(|| lock(&sink.lines).iter().any(|l| l == "up")).await;

        let again = direct.start(
            &pod(dir.path(), true),
            server(dir.path(), port, "true"),
            sink.clone(),
        );
        assert_eq!(again.expect_err("refused").code, ErrorCode::Conflict);
        assert!(direct.connect(dir.path().to_owned(), port).await.is_ok());
        let other = direct
            .connect(dir.path().to_owned(), port.wrapping_add(1))
            .await;
        assert_eq!(other.err().map(|e| e.code), Some(ErrorCode::NotFound));

        until(|| dir.path().join("child").exists()).await;
        let child: i32 = std::fs::read_to_string(dir.path().join("child"))
            .expect("test setup")
            .trim()
            .parse()
            .expect("test setup");
        direct.stop(&ServerId("web".into()), Duration::from_secs(1));
        direct.ended(dir.path().to_owned()).await;
        let statuses = lock(&sink.statuses).clone();
        assert!(statuses.contains(&ServerStatus::Stopping), "{statuses:?}");
        assert!(
            matches!(statuses.last(), Some(ServerStatus::Exited { .. })),
            "{statuses:?}"
        );
        let pid = rustix::process::Pid::from_raw(child).expect("test setup");
        until(|| gone(pid)).await;
    }

    #[tokio::test]
    async fn setup_runs_steps_in_order_and_stops_at_a_failed_or_slow_one() {
        let dir = tempfile::tempdir().expect("test setup");
        let direct = Direct::default();
        let sink = Arc::new(Seen::default());
        let step = |script: &str, timeout_ms| SetupStep {
            line: sh(dir.path(), script),
            timeout: Duration::from_millis(timeout_ms),
        };
        let unsandboxed = pod(dir.path(), true);
        let steps = vec![
            step("echo one", 2000),
            step("exit 3", 2000),
            step("touch never", 2000),
        ];
        let end = direct
            .setup(unsandboxed.clone(), steps, sink.clone())
            .await
            .expect("test setup");
        assert_eq!(
            end,
            SetupEnd::Failed {
                step: 1,
                code: Some(3),
                reason: None
            }
        );
        assert_eq!(*lock(&sink.steps), [0, 1]);
        assert_eq!(*lock(&sink.lines), ["one"]);
        assert!(!dir.path().join("never").exists());

        let end = direct.setup(
            unsandboxed.clone(),
            vec![step("sleep 30", 50)],
            sink.clone(),
        );
        assert_eq!(
            end.await.expect("test setup"),
            SetupEnd::TimedOut { step: 0 }
        );
        let missing = vec![SetupStep {
            line: CommandLine {
                program: "ovra-no-such-program".into(),
                ..sh(dir.path(), "")
            },
            timeout: Duration::from_secs(1),
        }];
        let end = direct
            .setup(unsandboxed, missing, sink)
            .await
            .expect("test setup");
        assert!(matches!(
            end,
            SetupEnd::Failed {
                step: 0,
                code: None,
                reason: Some(_)
            }
        ));
    }

    fn free_port() -> u16 {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("test setup");
        listener.local_addr().expect("test setup").port()
    }

    #[tokio::test]
    async fn a_port_another_program_holds_is_refused() {
        let dir = tempfile::tempdir().expect("test setup");
        let held = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("test setup");
        let port = held.local_addr().expect("test setup").port();
        let sink = Arc::new(Seen::default());
        let err = Direct::default()
            .start(
                &pod(dir.path(), true),
                server(dir.path(), port, "touch ran"),
                sink,
            )
            .expect_err("refused");
        assert_eq!(err.code, ErrorCode::Conflict);
        assert!(!dir.path().join("ran").exists());
    }

    /// Starts the server again from its own end report, as a restart does.
    #[derive(Debug)]
    struct Restarts {
        direct: Arc<Direct>,
        pod: PodSpec,
        again: DevServerSpec,
        started: Mutex<Option<Result<()>>>,
    }

    impl ServerSink for Restarts {
        fn output(&self, _: &ServerId, _: u64, _: Vec<String>) {}
        fn status(&self, _: &ServerId, generation: u64, status: ServerStatus) {
            if generation == 1 && matches!(status, ServerStatus::Exited { .. }) {
                let sink = Arc::new(Seen::default());
                let started = self.direct.start(&self.pod, self.again.clone(), sink);
                *lock(&self.started) = Some(started);
            }
        }
    }

    #[tokio::test]
    async fn a_server_that_ended_starts_again_at_once() {
        let dir = tempfile::tempdir().expect("test setup");
        let port = free_port();
        let direct = Arc::new(Direct::default());
        let again = DevServerSpec {
            generation: 2,
            ..server(dir.path(), port, "sleep 30")
        };
        let sink = Arc::new(Restarts {
            direct: direct.clone(),
            pod: pod(dir.path(), true),
            again,
            started: Mutex::new(None),
        });
        direct
            .start(
                &pod(dir.path(), true),
                server(dir.path(), port, "true"),
                sink.clone(),
            )
            .expect("test setup");
        until(|| lock(&sink.started).is_some()).await;
        assert!(
            matches!(*lock(&sink.started), Some(Ok(()))),
            "{:?}",
            sink.started
        );
        direct.stop(&ServerId("web".into()), Duration::ZERO);
        direct.ended(dir.path().to_owned()).await;
    }

    #[tokio::test]
    async fn one_setup_at_a_time_runs_in_a_work_dir() {
        let dir = tempfile::tempdir().expect("test setup");
        let direct = Direct::default();
        let sink = Arc::new(Seen::default());
        let slow = vec![SetupStep {
            line: sh(dir.path(), "sleep 30"),
            timeout: Duration::from_secs(30),
        }];
        let mut first = Box::pin(direct.setup(pod(dir.path(), true), slow.clone(), sink.clone()));
        let second = async {
            until(|| lock(&sink.steps).len() == 1).await;
            let err = direct.setup(pod(dir.path(), true), slow.clone(), sink.clone());
            assert_eq!(err.await.expect_err("refused").code, ErrorCode::Conflict);
            let mut ended = std::pin::pin!(direct.ended(dir.path().to_owned()));
            assert!(futures_poll(&mut ended).is_none());
        };
        tokio::select! {
            _ = &mut first => panic!("the slow step ended"),
            () = second => {}
        }
        // Dropping the first ends it and its steps.
        drop(first);
        direct.ended(dir.path().to_owned()).await;
    }

    /// Polls `future` once.
    fn futures_poll<F: Future + Unpin>(future: &mut F) -> Option<F::Output> {
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(waker);
        match std::pin::Pin::new(future).poll(&mut cx) {
            std::task::Poll::Ready(out) => Some(out),
            std::task::Poll::Pending => None,
        }
    }

    /// Whether `pid` ended; a child of the server's that no one reaps
    /// stays a zombie.
    fn gone(pid: rustix::process::Pid) -> bool {
        let stat = std::fs::read_to_string(format!("/proc/{}/stat", pid.as_raw_nonzero()));
        let zombie =
            stat.is_ok_and(|s| s.rsplit_once(") ").is_some_and(|(_, r)| r.starts_with('Z')));
        zombie || rustix::process::test_kill_process(pid).is_err()
    }

    #[test]
    fn only_cmds_own_command_line_passes_as_written() {
        let args = |list: &[&str]| list.iter().map(OsString::from).collect::<Vec<_>>();
        let cmd = Path::new("C:/Windows/System32/CMD.EXE");
        let line = args(&["/d", "/s", "/c", "echo \"a b\""]);
        assert_eq!(
            as_written(cmd, &line),
            Some(std::ffi::OsStr::new("echo \"a b\""))
        );
        assert_eq!(as_written(Path::new("node.exe"), &line), None);
        assert_eq!(as_written(cmd, &args(&["/c", "echo"])), None);
        assert_eq!(as_written(cmd, &args(&["/d", "/s", "/c", "a", "b"])), None);
    }

    #[test]
    fn a_program_is_found_in_absolute_folders_or_the_lines_own_folder() {
        let dir = tempfile::tempdir().expect("test setup");
        std::fs::write(dir.path().join("pnpm.cmd"), "").expect("test setup");
        std::fs::write(dir.path().join("node.exe"), "").expect("test setup");
        let path = std::env::join_paths([Path::new("."), dir.path()]).expect("test setup");
        let exts = [OsString::from(".EXE"), OsString::from(".cmd")];
        let line = |program: &str| CommandLine {
            program: program.into(),
            ..sh(Path::new("/w"), "")
        };
        let resolved =
            |program: &str, path: &std::ffi::OsStr| resolve(&line(program), Some(path), &exts).ok();
        assert_eq!(resolved("pnpm", &path), Some(dir.path().join("pnpm.cmd")));
        assert_eq!(
            resolved("node.exe", &path),
            Some(dir.path().join("node.exe"))
        );
        assert_eq!(resolved("deno", &path), None);
        // With folders it is the line's own folder's, never Ovra's.
        assert_eq!(
            resolved("./dev.cmd", &path),
            Some(PathBuf::from("/w/./dev.cmd"))
        );
        assert_eq!(
            resolved("node_modules/.bin/vite", &path),
            Some(PathBuf::from("/w/node_modules/.bin/vite"))
        );
        let relative = std::env::join_paths([Path::new("bin")]).expect("test setup");
        assert_eq!(resolved("pnpm", &relative), None);
        // Elsewhere than on Windows a name is taken only as written.
        assert_eq!(resolve(&line("pnpm"), Some(&path), &[]).ok(), None);
        assert_eq!(
            resolve(&line("pnpm.cmd"), Some(&path), &[]).ok(),
            Some(dir.path().join("pnpm.cmd"))
        );
    }
}
