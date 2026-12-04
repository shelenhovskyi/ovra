//! Agents' long runs (`docs/specs/long-runs.md`). Contract:
//! `ovra_core::services::LongRuns`; fake: `ovra_core::fakes::FakeLongRuns`.
//!
//! Each run gets a pseudo-terminal of its own, so tools write their output
//! line by line, and stopping it hangs up every process it started. One
//! thread copies the output to the log, another waits for the end.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{CommandLine, LongRunEnded, LongRuns, Result};
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};

use crate::lock;

/// What of Ovra's environment a run keeps: a command of an agent gets no
/// more than it needs to run, never Ovra's own variables. The line's own
/// variables (the sandbox's) apply after these.
const KEPT_ENV: [&str; 8] = [
    "HOME", "USER", "LOGNAME", "SHELL", "LANG", "LC_ALL", "LC_CTYPE", "TMPDIR",
];

/// How long the end waits for the last output to reach the log, once the
/// command ended; a process it left behind may keep the terminal open.
const LAST_OUTPUT: Duration = Duration::from_secs(2);

/// The real long runs.
#[derive(Default)]
pub struct LongRunner {
    runs: Arc<Mutex<HashMap<String, Running>>>,
}

struct Running {
    killer: Box<dyn ChildKiller + Send + Sync>,
    /// Dropped when it ends or is stopped: the terminal hangs up.
    master: Box<dyn MasterPty + Send>,
}

impl std::fmt::Debug for LongRunner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LongRunner").finish_non_exhaustive()
    }
}

impl LongRunner {
    pub fn new() -> Self {
        Self::default()
    }
}

fn internal(message: String) -> ProtocolError {
    ProtocolError::new(ErrorCode::Internal, message)
}

fn command(line: &CommandLine) -> CommandBuilder {
    let mut cmd = CommandBuilder::new(&line.program);
    cmd.args(&line.args);
    cmd.cwd(&line.cwd);
    cmd.env_clear();
    for name in KEPT_ENV {
        if let Some(value) = std::env::var_os(name) {
            cmd.env(name, value);
        }
    }
    match ovra_core::child_path::login() {
        Some(path) => cmd.env("PATH", path),
        None => cmd.env(
            "PATH",
            ovra_core::child_path::absolute(std::env::var_os("PATH")),
        ),
    }
    cmd.env("TERM", "dumb");
    for (name, value) in &line.env {
        match value {
            Some(value) => cmd.env(name, value),
            None => cmd.env_remove(name),
        }
    }
    cmd
}

impl LongRuns for LongRunner {
    fn start(&self, id: &str, line: CommandLine, log: PathBuf, ended: LongRunEnded) -> Result<()> {
        if !line.cwd.is_dir() {
            return Err(ProtocolError::new(
                ErrorCode::NotFound,
                format!("folder {} does not exist", line.cwd.display()),
            ));
        }
        if let Some(dir) = log.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| internal(format!("cannot make {}: {e}", dir.display())))?;
        }
        let mut file = File::create(&log)
            .map_err(|e| internal(format!("cannot write {}: {e}", log.display())))?;
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: 50,
                cols: 200,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| internal(format!("cannot open a terminal: {e}")))?;
        let mut child = pair
            .slave
            .spawn_command(command(&line))
            .map_err(|e| internal(format!("cannot start the command: {e}")))?;
        drop(pair.slave);
        let mut reader = match pair.master.try_clone_reader() {
            Ok(reader) => reader,
            Err(e) => {
                let _ = child.kill();
                return Err(internal(format!("cannot read the command's output: {e}")));
            }
        };
        lock(&self.runs).insert(
            id.to_owned(),
            Running {
                killer: child.clone_killer(),
                master: pair.master,
            },
        );
        let (copied, done) = mpsc::channel::<()>();
        thread::spawn(move || {
            let mut buf = [0u8; 8192];
            while let Ok(n) = reader.read(&mut buf) {
                if n == 0 || file.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
            let _ = file.flush();
            let _ = copied.send(());
        });
        let runs = Arc::clone(&self.runs);
        let id = id.to_owned();
        thread::spawn(move || {
            let status = child.wait();
            // The terminal hangs up on what the command left running.
            drop(lock(&runs).remove(&id));
            let _ = done.recv_timeout(LAST_OUTPUT);
            let code = match status {
                Ok(s) if s.signal().is_none() => i32::try_from(s.exit_code()).ok(),
                _ => None,
            };
            ended(code);
        });
        Ok(())
    }

    fn tail(&self, log: &Path, max: usize) -> Result<(String, bool)> {
        let mut file =
            File::open(log).map_err(|e| internal(format!("cannot read {}: {e}", log.display())))?;
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        let skip = len.saturating_sub(max as u64);
        if skip > 0 {
            use std::io::Seek;
            file.seek(std::io::SeekFrom::Start(skip))
                .map_err(|e| internal(format!("cannot read {}: {e}", log.display())))?;
        }
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)
            .map_err(|e| internal(format!("cannot read {}: {e}", log.display())))?;
        let text = String::from_utf8_lossy(&bytes).replace("\r\n", "\n");
        Ok((text, skip > 0))
    }

    fn stop(&self, id: &str) {
        if let Some(mut run) = lock(&self.runs).remove(id) {
            let _ = run.killer.kill();
            drop(run.master);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn line(dir: &Path, script: &str) -> CommandLine {
        CommandLine {
            program: PathBuf::from("/bin/sh"),
            args: vec!["-c".into(), script.into()],
            env: vec![("OVRA_SECRET_TEST".into(), None)],
            cwd: dir.to_path_buf(),
        }
    }

    fn run(
        runner: &LongRunner,
        id: &str,
        line: CommandLine,
        log: &Path,
    ) -> mpsc::Receiver<Option<i32>> {
        let (tx, rx) = mpsc::channel();
        let ended: LongRunEnded = Box::new(move |code| {
            let _ = tx.send(code);
        });
        runner
            .start(id, line, log.to_path_buf(), ended)
            .unwrap_or_else(|e| panic!("{e}"));
        rx
    }

    #[test]
    fn a_run_writes_its_output_to_the_log_and_ends_with_its_code() {
        let dir = std::env::temp_dir().join(format!("ovra-long-run-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
        let log = dir.join("runs").join("r1.log");
        let runner = LongRunner::new();
        let ended = run(
            &runner,
            "r1",
            line(&dir, "echo tests ran; pwd; exit 3"),
            &log,
        );
        let code = ended.recv_timeout(Duration::from_secs(2));
        assert_eq!(code, Ok(Some(3)));
        let (text, more) = runner.tail(&log, 1000).unwrap_or_else(|e| panic!("{e}"));
        assert!(text.contains("tests ran\n"), "{text:?}");
        assert!(!more);
        let (end, more) = runner.tail(&log, 4).unwrap_or_else(|e| panic!("{e}"));
        assert!(more && end.len() <= 4);

        let ended = run(&runner, "r2", line(&dir, "exec sleep 30"), &log);
        runner.stop("r2");
        assert_eq!(ended.recv_timeout(Duration::from_secs(2)), Ok(None));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
