//! Agents' scripts calling Ovra's tools (`docs/specs/code-mode.md`): Python
//! run by Monty in a worker process, so a crash in the interpreter ends only
//! that script. The worker is Ovra's own binary started with
//! [`WORKER_FLAG`]; its `main` calls [`worker_if_asked`] first.

#[cfg(target_os = "linux")]
mod confine;
mod convert;
mod message;
mod worker;

use std::ffi::OsString;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use ovra_core::services::{BoxFuture, CodeHost, CodeLimits, CodeOutcome, CodeRunner};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use message::{Answer, Done, FromWorker, Start};

/// The first argument that makes Ovra's binary a script worker.
pub const WORKER_FLAG: &str = "--ovra-code-worker";

/// A script may run this long in all, its calls included, before Ovra
/// stops the worker.
const WALL_LIMIT: Duration = Duration::from_secs(15 * 60);

/// The longest message Ovra reads from a worker: a call or the result,
/// which are cut far shorter afterwards anyway.
const MAX_LINE: u64 = 4 * 1024 * 1024;

/// Native stack for the interpreter, as Monty's own worker gives it: the
/// same budget on every OS (Windows' main thread has 1 MiB).
const STACK: usize = 16 * 1024 * 1024;

/// Runs scripts in workers started as `program args.. WORKER_FLAG`.
#[derive(Debug, Clone)]
pub struct MontyRunner {
    program: PathBuf,
    args: Vec<OsString>,
}

impl MontyRunner {
    /// Workers of `program` (usually `std::env::current_exe()`), with
    /// `args` before the flag.
    pub fn new(program: PathBuf, args: Vec<OsString>) -> Self {
        Self { program, args }
    }
}

/// The runner for this binary: its own workers on every OS (on Linux the
/// worker also confines itself; elsewhere the interpreter and the separate
/// process are the containment, owner 2026-12-07), a refusal when the
/// binary's own path is not known, so nothing else on `PATH` ever runs as
/// the worker.
pub fn runner() -> Arc<dyn CodeRunner> {
    match std::env::current_exe() {
        Ok(program) => Arc::new(MontyRunner::new(program, Vec::new())),
        Err(_) => Arc::new(NotHere),
    }
}

/// Refuses every script.
#[derive(Debug)]
struct NotHere;

impl CodeRunner for NotHere {
    fn run<'a>(
        &'a self,
        _code: &'a str,
        _functions: &'a [String],
        _limits: CodeLimits,
        _host: &'a dyn CodeHost,
    ) -> BoxFuture<'a, CodeOutcome> {
        Box::pin(async {
            CodeOutcome {
                result: Err(
                    "running code is not available on this computer; call the tools directly"
                        .to_owned(),
                ),
                printed: String::new(),
            }
        })
    }
}

impl CodeRunner for MontyRunner {
    fn run<'a>(
        &'a self,
        code: &'a str,
        functions: &'a [String],
        limits: CodeLimits,
        host: &'a dyn CodeHost,
    ) -> BoxFuture<'a, CodeOutcome> {
        Box::pin(async move {
            let start = Start {
                code: code.to_owned(),
                functions: functions.to_vec(),
                time_ms: u64::try_from(limits.time.as_millis()).unwrap_or(u64::MAX),
                calls: limits.calls,
                memory: limits.memory,
            };
            let done = match tokio::time::timeout(WALL_LIMIT, self.drive(&start, host)).await {
                Ok(Ok(done)) => done,
                Ok(Err(error)) => Done {
                    result: Err(error),
                    printed: String::new(),
                },
                Err(_) => Done {
                    result: Err(format!(
                        "TimeoutError: the script ran over {} minutes",
                        WALL_LIMIT.as_secs() / 60
                    )),
                    printed: String::new(),
                },
            };
            CodeOutcome {
                result: done.result,
                printed: done.printed,
            }
        })
    }
}

impl MontyRunner {
    /// Starts a worker, passes its calls to `host` and returns how it ended.
    /// The worker is killed when this ends early.
    async fn drive(&self, start: &Start, host: &dyn CodeHost) -> Result<Done, String> {
        let mut child = Command::new(&self.program)
            .args(&self.args)
            .arg(WORKER_FLAG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .env_clear()
            .envs(std::env::var_os("SYSTEMROOT").map(|root| ("SYSTEMROOT", root)))
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("could not start the script worker: {e}"))?;
        let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err("could not start the script worker".to_owned());
        };
        let mut output = BufReader::new(output);
        send(&mut input, start).await?;
        loop {
            let mut line = Vec::new();
            (&mut output)
                .take(MAX_LINE + 1)
                .read_until(b'\n', &mut line)
                .await
                .map_err(|e| e.to_string())?;
            if line.is_empty() {
                let _ = child.wait().await;
                return Err(
                    "the script stopped unexpectedly: it used too much memory or went too deep"
                        .to_owned(),
                );
            }
            if line.len() as u64 > MAX_LINE {
                return Err(format!(
                    "the script's call or result is over {} MiB; return less",
                    MAX_LINE / (1024 * 1024)
                ));
            }
            match serde_json::from_slice::<FromWorker>(&line).map_err(|e| e.to_string())? {
                FromWorker::Done(done) => return Ok(done),
                FromWorker::Call { name, arguments } => {
                    let answer = match host.call(&name, arguments).await {
                        Ok(value) => Answer::Value(value),
                        Err(error) => Answer::Error(error),
                    };
                    send(&mut input, &answer).await?;
                }
            }
        }
    }
}

async fn send(
    input: &mut tokio::process::ChildStdin,
    message: &impl serde::Serialize,
) -> Result<(), String> {
    let mut line = serde_json::to_vec(message).map_err(|e| e.to_string())?;
    line.push(b'\n');
    input.write_all(&line).await.map_err(|e| e.to_string())?;
    input.flush().await.map_err(|e| e.to_string())
}

/// Serves one script and exits when the process was started with
/// [`WORKER_FLAG`]; returns at once otherwise. Call it first in `main`.
pub fn worker_if_asked() {
    if std::env::args_os()
        .nth(1)
        .is_none_or(|flag| flag != WORKER_FLAG)
    {
        return;
    }
    std::process::exit(worker());
}

/// Reads [`Start`], confines this process and runs the script on a thread
/// with [`STACK`]; returns the exit code.
fn worker() -> i32 {
    let mut line = String::new();
    if std::io::stdin().lock().read_line(&mut line).is_err() {
        return 2;
    }
    let Ok(start) = serde_json::from_str::<Start>(&line) else {
        return 2;
    };
    hold_memory(start.memory);
    #[cfg(target_os = "linux")]
    if confine::apply().is_err() {
        // Run nothing unconfined that the kernel could have confined.
        return 4;
    }
    std::thread::Builder::new()
        .name("ovra-code-worker".to_owned())
        .stack_size(STACK)
        .spawn(move || serve(&start))
        .ok()
        .and_then(|thread| thread.join().ok())
        .unwrap_or(101)
}

/// Runs `start`, answering each call through stdin and stdout.
fn serve(start: &Start) -> i32 {
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    let mut ask = |name: &str, arguments: serde_json::Value| -> Answer {
        let call = FromWorker::Call {
            name: name.to_owned(),
            arguments,
        };
        let mut answer = String::new();
        let sent = serde_json::to_writer(&mut output, &call).is_ok()
            && output.write_all(b"\n").is_ok()
            && output.flush().is_ok();
        if !sent || input.read_line(&mut answer).is_err() {
            // Ovra is gone: nothing more to run for.
            std::process::exit(3);
        }
        serde_json::from_str(&answer).unwrap_or_else(|e| Answer::Error(e.to_string()))
    };
    let done = worker::run(start, &mut ask);
    let mut output = std::io::stdout().lock();
    let _ = serde_json::to_writer(&mut output, &FromWorker::Done(done));
    let _ = output.write_all(b"\n");
    let _ = output.flush();
    0
}

/// Holds this process's data (heap and private mappings) to `bytes` where
/// the OS can; the binary's own mappings (a whole app's libraries) do not
/// count against the script.
#[cfg(unix)]
fn hold_memory(bytes: u64) {
    use rustix::process::{Resource, Rlimit, setrlimit};
    let limit = Rlimit {
        current: Some(bytes),
        maximum: Some(bytes),
    };
    // A refusal leaves the limit as it was.
    let _ = setrlimit(Resource::Data, limit);
}

#[cfg(not(unix))]
fn hold_memory(_: u64) {}

#[cfg(test)]
mod tests;
