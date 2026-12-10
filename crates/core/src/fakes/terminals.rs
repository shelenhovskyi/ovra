//! Terminals, long runs and debuggers that echo.

#[allow(clippy::wildcard_imports)]
use super::*;
use crate::protocol::terminals::{TermSize, TerminalId, TerminalsEvent};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{BoxFuture, CommandLine, EventSink, Result, TerminalService};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Long runs that run nothing: each waits until a test ends it with
/// [`FakeLongRuns::end`], and its log holds what the test said it wrote.
#[derive(Default)]
pub struct FakeLongRuns {
    /// Each run started: its id, line and log.
    pub started: Mutex<Vec<(String, CommandLine, PathBuf)>>,
    /// Each run stopped, by id.
    pub stopped: Mutex<Vec<String>>,
    /// Called once as the next run starts, before it runs.
    pub on_start: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    ended: Mutex<BTreeMap<String, crate::services::LongRunEnded>>,
    logs: Mutex<BTreeMap<PathBuf, String>>,
}

impl std::fmt::Debug for FakeLongRuns {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeLongRuns").finish_non_exhaustive()
    }
}

impl FakeLongRuns {
    /// Run `id` writes `output` to its log, still running.
    pub fn write(&self, id: &str, output: &str) {
        let log = lock(&self.started)
            .iter()
            .find(|(run, _, _)| run == id)
            .map(|(_, _, log)| log.clone());
        if let Some(log) = log {
            lock(&self.logs).entry(log).or_default().push_str(output);
        }
    }

    /// Ends run `id` with `code`, its log holding `output`.
    pub fn end(&self, id: &str, code: Option<i32>, output: &str) {
        let log = lock(&self.started)
            .iter()
            .find(|(run, _, _)| run == id)
            .map(|(_, _, log)| log.clone());
        if let Some(log) = log {
            lock(&self.logs).insert(log, output.to_owned());
        }
        let ended = lock(&self.ended).remove(id);
        if let Some(ended) = ended {
            ended(code);
        }
    }
}

impl crate::services::LongRuns for FakeLongRuns {
    fn start(
        &self,
        id: &str,
        line: CommandLine,
        log: PathBuf,
        ended: crate::services::LongRunEnded,
    ) -> Result<()> {
        let on_start = lock(&self.on_start).take();
        if let Some(on_start) = on_start {
            on_start();
        }
        lock(&self.started).push((id.to_owned(), line, log));
        lock(&self.ended).insert(id.to_owned(), ended);
        Ok(())
    }

    fn tail(&self, log: &Path, max: usize) -> Result<(String, bool)> {
        let all = lock(&self.logs).get(log).cloned().unwrap_or_default();
        let mut from = all.len().saturating_sub(max);
        while !all.is_char_boundary(from) {
            from += 1;
        }
        Ok((all[from..].to_owned(), from > 0))
    }

    fn read_at(&self, log: &Path, from: u64, max: usize) -> Result<Vec<u8>> {
        let text = lock(&self.logs).get(log).cloned().unwrap_or_default();
        let from = usize::try_from(from).unwrap_or(usize::MAX).min(text.len());
        let to = from.saturating_add(max).min(text.len());
        Ok(text.as_bytes()[from..to].to_vec())
    }

    fn stop(&self, id: &str) {
        lock(&self.stopped).push(id.to_owned());
        self.end(id, None, "");
    }
}

/// Terminals that echo their input back as output; ids are `t1`, `t2`, ...
/// The scrollback is everything echoed so far.
#[derive(Debug, Default)]
pub struct EchoTerminals {
    open: Mutex<Vec<EchoTerminal>>,
    opened: Mutex<u64>,
    /// The command each terminal of `open_command` runs, by id.
    pub commands: Mutex<Vec<(TerminalId, CommandLine)>>,
}

#[derive(Debug)]
struct EchoTerminal {
    id: TerminalId,
    cwd: PathBuf,
    size: TermSize,
    sink: EventSink,
    output: String,
    seq: u64,
    exited: bool,
}

impl EchoTerminals {
    /// Working directory and size of each open terminal.
    pub fn open_terminals(&self) -> Vec<(TerminalId, PathBuf, TermSize)> {
        lock(&self.open)
            .iter()
            .map(|t| (t.id.clone(), t.cwd.clone(), t.size))
            .collect()
    }

    /// The program in terminal `id` exits; its screen stays readable.
    pub fn exit(&self, id: &TerminalId) {
        let _ = self.with(id, |t| t.exited = true);
    }

    fn with<T>(&self, id: &TerminalId, f: impl FnOnce(&mut EchoTerminal) -> T) -> Result<T> {
        let mut open = lock(&self.open);
        let terminal = open
            .iter_mut()
            .find(|t| &t.id == id)
            .ok_or_else(|| not_found(format!("terminal {}", id.0)))?;
        Ok(f(terminal))
    }
}

impl TerminalService for EchoTerminals {
    fn open_command(
        &self,
        command: CommandLine,
        size: TermSize,
        sink: EventSink,
    ) -> Result<TerminalId> {
        let id = self.open(command.cwd.clone(), size, sink)?;
        lock(&self.commands).push((id.clone(), command));
        Ok(id)
    }

    fn open_agent(&self, line: CommandLine, size: TermSize, sink: EventSink) -> Result<TerminalId> {
        self.open_command(line, size, sink)
    }

    /// The echoed input's last `rows` lines, the cursor after it.
    fn screen(&self, id: &TerminalId, history: usize) -> Result<crate::services::TermScreen> {
        self.with(id, |t| {
            let lines: Vec<&str> = t.output.split(['\r', '\n']).collect();
            let keep = usize::from(t.size.rows) + history;
            let shown = &lines[lines.len().saturating_sub(keep)..];
            let last = shown.last().map_or(0, |l| l.chars().count());
            crate::services::TermScreen {
                text: shown.join("\n").trim_end().to_owned(),
                cursor: (
                    u16::try_from(shown.len().saturating_sub(1)).unwrap_or(u16::MAX),
                    u16::try_from(last).unwrap_or(u16::MAX),
                ),
                seq: t.seq,
                alternate: false,
                running: !t.exited,
            }
        })
    }

    fn open(&self, cwd: PathBuf, size: TermSize, sink: EventSink) -> Result<TerminalId> {
        let mut opened = lock(&self.opened);
        *opened += 1;
        let id = TerminalId(format!("t{opened}"));
        lock(&self.open).push(EchoTerminal {
            id: id.clone(),
            cwd,
            size,
            sink,
            output: String::new(),
            seq: 0,
            exited: false,
        });
        Ok(id)
    }

    fn input(&self, id: &TerminalId, data: &str) -> Result<()> {
        self.with(id, |t| {
            t.seq += 1;
            t.output.push_str(data);
            t.sink.emit(TerminalsEvent::Output {
                id: id.clone(),
                data: data.to_owned(),
                seq: t.seq,
            });
        })
    }

    fn resize(&self, id: &TerminalId, new: TermSize) -> Result<()> {
        self.with(id, |t| t.size = new)
    }

    fn close(&self, id: &TerminalId) -> Result<()> {
        let sink = self.with(id, |t| t.sink.clone())?;
        lock(&self.open).retain(|t| &t.id != id);
        sink.emit(TerminalsEvent::Exited {
            id: id.clone(),
            code: Some(0),
        });
        Ok(())
    }

    fn scrollback(&self, id: &TerminalId) -> Result<(String, u64)> {
        self.with(id, |t| (t.output.clone(), t.seq))
    }

    fn running(&self) -> usize {
        lock(&self.open).len()
    }
}

/// What a [`FakeDebuggers`] program does when it runs on.
#[derive(Debug, Clone)]
pub enum FakeDebugStep {
    /// It stops on thread 1 for `reason`, with this top frame
    /// (`stackTrace`'s first entry).
    Stop {
        reason: String,
        frame: serde_json::Value,
    },
    /// It writes `output` and ends with `code`.
    Exit { code: i64, output: String },
}

/// A debug adapter that runs nothing: it answers the requests Ovra sends as
/// an adapter would, and each start, continue or step takes the next
/// scripted [`FakeDebugStep`] (none: it keeps running).
#[derive(Default)]
pub struct FakeDebuggers {
    /// Each adapter started: its id and line.
    pub started: Mutex<Vec<(String, CommandLine)>>,
    /// Each request: the session id, command and arguments.
    pub requests: Mutex<Vec<(String, String, serde_json::Value)>>,
    /// What the program does next, in order.
    pub steps: Mutex<std::collections::VecDeque<FakeDebugStep>>,
    /// The next start fails to set up, the adapter saying this on stderr.
    pub missing: Mutex<Option<String>>,
    /// Breakpoint lines the adapter cannot place.
    pub unplaceable: Mutex<BTreeSet<u64>>,
    /// The locals `variables` gives.
    pub locals: Mutex<Vec<(String, String)>>,
    sinks: Mutex<BTreeMap<String, Arc<dyn crate::services::DebugSink>>>,
    frame: Mutex<serde_json::Value>,
}

impl std::fmt::Debug for FakeDebuggers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeDebuggers").finish_non_exhaustive()
    }
}

impl FakeDebuggers {
    fn run_on(&self, sink: &Arc<dyn crate::services::DebugSink>) {
        let step = lock(&self.steps).pop_front();
        match step {
            Some(FakeDebugStep::Stop { reason, frame }) => {
                *lock(&self.frame) = frame;
                sink.event(
                    "stopped",
                    serde_json::json!({"reason": reason, "threadId": 1}),
                );
            }
            Some(FakeDebugStep::Exit { code, output }) => {
                sink.event(
                    "output",
                    serde_json::json!({"category": "stdout", "output": output}),
                );
                sink.event("exited", serde_json::json!({"exitCode": code}));
                sink.event("terminated", serde_json::json!({}));
            }
            None => {}
        }
    }

    fn end(&self, id: &str, stderr: &str) {
        let sink = lock(&self.sinks).remove(id);
        if let Some(sink) = sink {
            sink.ended(stderr.to_owned());
        }
    }
}

impl crate::services::Debuggers for FakeDebuggers {
    fn start(
        &self,
        id: &str,
        line: CommandLine,
        sink: Arc<dyn crate::services::DebugSink>,
    ) -> Result<()> {
        lock(&self.started).push((id.to_owned(), line));
        lock(&self.sinks).insert(id.to_owned(), sink);
        Ok(())
    }

    fn request(
        &self,
        id: &str,
        command: &str,
        arguments: serde_json::Value,
    ) -> BoxFuture<'static, Result<serde_json::Value>> {
        use serde_json::json;
        lock(&self.requests).push((id.to_owned(), command.to_owned(), arguments.clone()));
        let Some(sink) = lock(&self.sinks).get(id).cloned() else {
            return Box::pin(async { Err(ProtocolError::new(ErrorCode::NotFound, "ended")) });
        };
        let answer = match command {
            "initialize" => match lock(&self.missing).take() {
                Some(stderr) => {
                    self.end(id, &stderr);
                    Err(ProtocolError::new(
                        ErrorCode::NotFound,
                        "the debugger ended",
                    ))
                }
                None => Ok(json!({"supportsConfigurationDoneRequest": true})),
            },
            "launch" => {
                sink.event("initialized", json!({}));
                Ok(json!({}))
            }
            "setBreakpoints" => {
                let unplaceable = lock(&self.unplaceable).clone();
                let placed: Vec<serde_json::Value> = arguments["breakpoints"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .iter()
                    .map(|b| {
                        let line = b["line"].as_u64().unwrap_or(0);
                        if unplaceable.contains(&line) {
                            json!({"verified": false, "message": "no code here"})
                        } else {
                            json!({"verified": true, "line": line})
                        }
                    })
                    .collect();
                Ok(json!({ "breakpoints": placed }))
            }
            "setExceptionBreakpoints" => Ok(json!({})),
            "configurationDone" | "continue" | "next" | "stepIn" | "stepOut" => {
                self.run_on(&sink);
                Ok(json!({}))
            }
            "stackTrace" => {
                let top = lock(&self.frame).clone();
                Ok(json!({"stackFrames": [top, {"id": 2, "name": "main", "line": 1}]}))
            }
            "scopes" => Ok(json!({"scopes": [
                {"name": "Locals", "presentationHint": "locals", "variablesReference": 7}
            ]})),
            "variables" => {
                let locals: Vec<serde_json::Value> = lock(&self.locals)
                    .iter()
                    .map(|(name, value)| json!({"name": name, "value": value}))
                    .collect();
                Ok(json!({ "variables": locals }))
            }
            "evaluate" => Ok(
                json!({"result": format!("= {}", arguments["expression"].as_str().unwrap_or(""))}),
            ),
            "disconnect" => {
                self.end(id, "");
                Ok(json!({}))
            }
            other => Err(ProtocolError::new(
                ErrorCode::BadRequest,
                format!("unknown {other}"),
            )),
        };
        Box::pin(async move { answer })
    }

    fn stop(&self, id: &str) {
        self.end(id, "");
    }
}
