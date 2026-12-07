//! Debug adapters for agents (`docs/specs/debugger.md`): the person's
//! `lldb-dap` or debugpy, started from a line the core decided, spoken to
//! over the Debug Adapter Protocol on their stdio. This crate knows no
//! adapter and no tool: it frames messages, matches each response to its
//! request and hands events on. Requests an adapter makes of Ovra are
//! refused.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{BoxFuture, CommandLine, DebugSink, Debuggers, Result};
use serde_json::{Value, json};
use tokio::sync::oneshot;

/// The largest message read from an adapter; a larger one ends the session.
const MAX_MESSAGE: usize = 64 << 20;
/// What is kept of an adapter's stderr for its end.
const STDERR_KEPT: usize = 4 << 10;
/// The longest header line; a longer one ends the session.
const MAX_HEADER: u64 = 1 << 10;

/// The adapters running now, by debug session id.
#[derive(Debug, Default)]
pub struct Adapters {
    sessions: Arc<Mutex<HashMap<String, Arc<Session>>>>,
}

impl Adapters {
    pub fn new() -> Self {
        Self::default()
    }
}

type Waiting = HashMap<i64, oneshot::Sender<Result<Value>>>;

#[derive(Debug)]
struct Session {
    stdin: Mutex<ChildStdin>,
    seq: AtomicI64,
    waiting: Mutex<Waiting>,
    /// The adapter, and whether it was reaped: then its pid (and group)
    /// may be another process's.
    child: Mutex<(Child, bool)>,
}

impl Session {
    fn send(&self, message: &Value) -> std::io::Result<()> {
        let mut stdin = lock(&self.stdin);
        write_message(&mut *stdin, message)
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn ended_err() -> ProtocolError {
    ProtocolError::new(ErrorCode::NotFound, "the debugger ended")
}

impl Debuggers for Adapters {
    fn start(&self, id: &str, line: CommandLine, sink: Arc<dyn DebugSink>) -> Result<()> {
        let mut command = Command::new(&line.program);
        command
            .args(&line.args)
            .current_dir(&line.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env_clear();
        for name in ovra_core::child_path::KEPT_ENV {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        let path = match ovra_core::child_path::login() {
            Some(path) => path.to_owned(),
            None => ovra_core::child_path::absolute(std::env::var_os("PATH")),
        };
        command.env("PATH", path);
        for (name, value) in &line.env {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        // Its own group, so that stopping it ends what it started too.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command.spawn().map_err(|e| {
            ProtocolError::new(
                ErrorCode::Unavailable,
                format!("could not start {}: {e}", line.program.display()),
            )
        })?;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            let _ = child.kill();
            return Err(ProtocolError::new(
                ErrorCode::Internal,
                "no pipes to the debugger",
            ));
        };
        let session = Arc::new(Session {
            stdin: Mutex::new(stdin),
            seq: AtomicI64::new(0),
            waiting: Mutex::new(HashMap::new()),
            child: Mutex::new((child, false)),
        });
        let old = lock(&self.sessions).insert(id.to_owned(), session.clone());
        if let Some(old) = old {
            kill(&old);
        }
        let errors = std::thread::spawn(move || keep_end(stderr));
        let sessions = self.sessions.clone();
        let id = id.to_owned();
        std::thread::spawn(move || {
            let mut out = BufReader::new(stdout);
            while let Ok(Some(message)) = read_message(&mut out) {
                handle(&session, &*sink, message);
            }
            {
                let mut all = lock(&sessions);
                if all.get(&id).is_some_and(|s| Arc::ptr_eq(s, &session)) {
                    all.remove(&id);
                }
            }
            for (_, waiter) in lock(&session.waiting).drain() {
                let _ = waiter.send(Err(ended_err()));
            }
            kill(&session);
            {
                let mut child = lock(&session.child);
                let _ = child.0.wait();
                child.1 = true;
            }
            sink.ended(errors.join().unwrap_or_default());
        });
        Ok(())
    }

    fn request(
        &self,
        id: &str,
        command: &str,
        arguments: Value,
    ) -> BoxFuture<'static, Result<Value>> {
        let Some(session) = lock(&self.sessions).get(id).cloned() else {
            return Box::pin(async { Err(ended_err()) });
        };
        let seq = session.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let (tx, rx) = oneshot::channel();
        lock(&session.waiting).insert(seq, tx);
        let message = json!({
            "seq": seq,
            "type": "request",
            "command": command,
            "arguments": arguments,
        });
        if session.send(&message).is_err() {
            lock(&session.waiting).remove(&seq);
            return Box::pin(async { Err(ended_err()) });
        }
        Box::pin(async move { rx.await.unwrap_or_else(|_| Err(ended_err())) })
    }

    fn stop(&self, id: &str) {
        let session = lock(&self.sessions).remove(id);
        if let Some(session) = session {
            kill(&session);
        }
    }
}

/// One message from the adapter: a response to its waiter, an event to the
/// sink, a request of its own refused.
fn handle(session: &Session, sink: &dyn DebugSink, message: Value) {
    match message.get("type").and_then(Value::as_str) {
        Some("response") => {
            let Some(seq) = message.get("request_seq").and_then(Value::as_i64) else {
                return;
            };
            let Some(waiter) = lock(&session.waiting).remove(&seq) else {
                return;
            };
            let answer = if message.get("success").and_then(Value::as_bool) == Some(true) {
                Ok(message.get("body").cloned().unwrap_or(Value::Null))
            } else {
                let said = message
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("the debugger refused it");
                let detail = message
                    .pointer("/body/error/format")
                    .and_then(Value::as_str);
                let text = match detail {
                    Some(detail) if detail != said => format!("{said}: {detail}"),
                    _ => said.to_owned(),
                };
                Err(ProtocolError::new(ErrorCode::BadRequest, text))
            };
            let _ = waiter.send(answer);
        }
        Some("event") => {
            if let Some(event) = message.get("event").and_then(Value::as_str) {
                sink.event(event, message.get("body").cloned().unwrap_or(Value::Null));
            }
        }
        Some("request") => {
            let seq = session.seq.fetch_add(1, Ordering::Relaxed) + 1;
            let _ = session.send(&json!({
                "seq": seq,
                "type": "response",
                "request_seq": message.get("seq").cloned().unwrap_or(Value::Null),
                "command": message.get("command").cloned().unwrap_or(Value::Null),
                "success": false,
                "message": "Ovra does not do this for a debugger",
            }));
        }
        _ => {}
    }
}

/// Kills the adapter's process group, or the adapter alone where there is
/// no group.
fn kill(session: &Session) {
    let mut child = lock(&session.child);
    let (child, reaped) = &mut *child;
    if *reaped {
        return;
    }
    if !kill_group(child.id()) {
        let _ = child.kill();
    }
}

/// Kills process group `leader` with `SIGKILL`; whether that worked.
/// Through `kill(1)`, as this workspace forbids `unsafe`.
#[cfg(unix)]
fn kill_group(leader: u32) -> bool {
    // Never group 0 or 1: those are not an adapter's.
    if leader <= 1 {
        return false;
    }
    ["/bin/kill", "/usr/bin/kill"].iter().any(|kill| {
        Command::new(kill)
            .args(["-KILL", "--", &format!("-{leader}")])
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    })
}

#[cfg(not(unix))]
fn kill_group(_: u32) -> bool {
    false
}

/// The last `STDERR_KEPT` bytes of what `from` writes, as text.
fn keep_end(mut from: impl Read) -> String {
    let mut kept: Vec<u8> = Vec::new();
    let mut buf = [0u8; 4096];
    while let Ok(n) = from.read(&mut buf) {
        if n == 0 {
            break;
        }
        kept.extend_from_slice(&buf[..n]);
        if kept.len() > STDERR_KEPT {
            kept.drain(..kept.len() - STDERR_KEPT);
        }
    }
    String::from_utf8_lossy(&kept).into_owned()
}

/// Writes `message` with its `Content-Length` header.
fn write_message(to: &mut impl Write, message: &Value) -> std::io::Result<()> {
    let body = message.to_string();
    write!(to, "Content-Length: {}\r\n\r\n{body}", body.len())?;
    to.flush()
}

/// Reads one message; `None` at the end of the stream. A message that is
/// not JSON, too large, or without a length ends the stream.
fn read_message(from: &mut impl BufRead) -> std::io::Result<Option<Value>> {
    let mut length: Option<usize> = None;
    loop {
        let mut header = String::new();
        let read = from.by_ref().take(MAX_HEADER).read_line(&mut header)?;
        if read == 0 {
            return Ok(None);
        }
        // Cut off by the limit: no adapter writes such a header.
        if !header.ends_with('\n') {
            return Ok(None);
        }
        let header = header.trim_end_matches(['\r', '\n']);
        if header.is_empty() {
            if length.is_some() {
                break;
            }
            continue;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().ok();
        }
    }
    let Some(length) = length.filter(|n| *n <= MAX_MESSAGE) else {
        return Ok(None);
    };
    let mut body = vec![0u8; length];
    from.read_exact(&mut body)?;
    Ok(serde_json::from_slice(&body).ok())
}

#[cfg(test)]
mod tests;
