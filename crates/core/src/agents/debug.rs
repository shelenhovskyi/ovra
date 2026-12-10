//! Agents' debugger (`debug_*` IDE tools, `docs/specs/debugger.md`): a
//! worker launches one program under the person's debug adapter (debugpy,
//! `lldb-dap`), stops it at breakpoints, reads its stack and values and
//! steps on. The program is decided as the agent's own shell call would be
//! (`Core::agent_command_as`) and launched exactly as decided: its words
//! become the adapter's launch arguments, nothing else runs it.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::watch;

use crate::Core;
use crate::protocol::agents::SessionId;
use crate::protocol::debug::{DebugEvent, DebugMark, DebugRequest, DebugResponse};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError, Response};
use crate::services::{DebugSink, ToolCaller};

type Result<T> = std::result::Result<T, ProtocolError>;

/// How long a start or a continue waits for the program to stop or end.
const WAIT: Duration = Duration::from_secs(60);
/// How long the adapter may take to answer a setup request.
const SETUP: Duration = Duration::from_secs(20);
/// How long a question about a stopped program may take.
const ASK: Duration = Duration::from_secs(10);
/// What an answer keeps of a value, of an evaluation and of the output.
const MAX_VALUE: usize = 200;
const MAX_EVAL: usize = 2_000;
const OUTPUT_KEPT: usize = 4_000;
/// How many frames and locals `debug_stack` gives.
const FRAMES: u64 = 20;
const LOCALS: usize = 30;
/// The longest breakpoint file, as `tools.json` says.
const MAX_FILE: usize = 1_000;
/// The most breakpoints one session places.
const MAX_BREAKPOINTS: usize = 64;

/// Finds the person's `lldb-dap` (LLVM 18+; Xcode's through `xcrun`).
const LLDB_DAP: &str = "if command -v lldb-dap >/dev/null 2>&1; then exec lldb-dap; \
elif command -v xcrun >/dev/null 2>&1; then exec xcrun lldb-dap; \
else echo 'lldb-dap is not installed' >&2; exit 127; fi";

/// Starts debugpy's adapter with the folder taken off `sys.path`.
const ADAPTER_MAIN: &str = "import sys; sys.path.pop(0); import runpy; \
runpy.run_module('debugpy.adapter', run_name='__main__', alter_sys=True)";

/// Why a program is not debugged outside a sandbox.
const OWN_ONLY: &str = "outside a sandbox debug_start debugs only a script or program in your \
folder (by a relative path), or `python -m pytest`";

/// The debug adapter for a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Adapter {
    Debugpy,
    Lldb,
}

impl Adapter {
    fn id(self) -> &'static str {
        match self {
            Adapter::Debugpy => "debugpy",
            Adapter::Lldb => "lldb-dap",
        }
    }

    fn missing(self) -> &'static str {
        match self {
            Adapter::Debugpy => {
                "debugpy is not installed for this Python; ask the person to install it \
                 (`python3 -m pip install debugpy`) or install it in the project's environment"
            }
            Adapter::Lldb => {
                "lldb-dap is not installed; it comes with LLVM 18 or newer, and with Xcode on a Mac"
            }
        }
    }
}

/// How a command is debugged: which adapter, the line that starts it and
/// the `launch` arguments that run the command.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Launch {
    pub(crate) adapter: Adapter,
    pub(crate) runs: String,
    pub(crate) arguments: Value,
}

impl Launch {
    /// The launch for `command` run in `cwd`, or why it cannot be debugged.
    pub(crate) fn of(command: &str, cwd: &Path) -> std::result::Result<Self, String> {
        let split = split(command)?;
        let at = split
            .iter()
            .take_while(|(w, unquoted)| *unquoted && is_assignment(w))
            .count();
        let words: Vec<String> = split.into_iter().map(|(w, _)| w).collect();
        let env: Vec<(String, String)> = words[..at]
            .iter()
            .filter_map(|w| w.split_once('='))
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        let rest = &words[at..];
        let Some(first) = rest.first() else {
            return Err("the command names no program".to_owned());
        };
        let name = first.rsplit('/').next().unwrap_or(first);
        let strings = |w: &[String]| Value::from(w.to_vec());
        let python = |python: &str, target: (&str, &str), args: &[String]| {
            let mut arguments = json!({
                "type": "python",
                "request": "launch",
                "name": "Ovra",
                "args": strings(args),
                "cwd": cwd,
                "env": env
                    .iter()
                    .map(|(k, v)| (k.clone(), Value::from(v.as_str())))
                    .collect::<serde_json::Map<_, _>>(),
                "console": "internalConsole",
                "redirectOutput": true,
                "justMyCode": true,
                "subProcess": false,
                "stopOnEntry": false,
            });
            arguments[target.0] = Value::from(target.1);
            Launch {
                adapter: Adapter::Debugpy,
                // Not `-m`: that puts the folder first on the adapter's
                // `sys.path`, and the project's own modules would load in it.
                runs: format!("exec {} -c {}", quote(python), quote(ADAPTER_MAIN)),
                arguments,
            }
        };
        if is_python(name) {
            return match rest.get(1).map(String::as_str) {
                Some("-m") => match rest.get(2) {
                    Some(module) => Ok(python(first, ("module", module), &rest[3..])),
                    None => Err("`-m` names no module".to_owned()),
                },
                Some(script) if !script.starts_with('-') => {
                    Ok(python(first, ("program", script), &rest[2..]))
                }
                _ => Err("debug_start runs a Python script or `-m module`".to_owned()),
            };
        }
        // Which Python a bare `pytest` runs is its own business: the
        // debugged one must be the one the command names.
        if name == "pytest" {
            return Err(
                "debug pytest as `python -m pytest ...` with the project's Python".to_owned(),
            );
        }
        if first.contains('/') {
            let program = cwd.join(first);
            return Ok(Launch {
                adapter: Adapter::Lldb,
                runs: LLDB_DAP.to_owned(),
                arguments: json!({
                    "name": "Ovra",
                    "request": "launch",
                    "program": program,
                    "args": strings(&rest[1..]),
                    "cwd": cwd,
                    "env": env.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>(),
                    "stopOnEntry": false,
                }),
            });
        }
        Err(
            "debug_start takes `python script.py ...`, `python -m module ...`, `pytest ...` or a \
             built program by its path (`./target/debug/app ...`, `.build/debug/App`)"
                .to_owned(),
        )
    }
}

impl Launch {
    /// Whether it runs the task's own code: a script or program in `cwd`
    /// (by its words, `..` taken as written), or pytest. Outside a sandbox
    /// only that is debugged, as `debug_eval` then runs code unasked.
    pub(crate) fn own(&self, cwd: &Path) -> bool {
        if let Some(module) = self.arguments["module"].as_str() {
            return module == "pytest";
        }
        let Some(program) = self.arguments["program"].as_str() else {
            return false;
        };
        let mut path = PathBuf::new();
        for part in cwd.join(program).components() {
            match part {
                Component::ParentDir => {
                    path.pop();
                }
                Component::CurDir => {}
                other => path.push(other),
            }
        }
        path.starts_with(cwd) && path != cwd
    }
}

fn is_python(name: &str) -> bool {
    name.strip_prefix("python")
        .is_some_and(|v| v.chars().all(|c| c.is_ascii_digit() || c == '.'))
}

fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty()
            && !name.starts_with(|c: char| c.is_ascii_digit())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// The command's words as a shell splits them, for one program: quotes
/// and backslashes are read, anything else a shell would act on is refused.
#[cfg(test)]
pub(crate) fn words(command: &str) -> std::result::Result<Vec<String>, String> {
    Ok(split(command)?.into_iter().map(|(w, _)| w).collect())
}

/// [`words`], each with whether a shell would take it as `NAME=value`: its
/// first `=` comes before any quote or backslash.
fn split(command: &str) -> std::result::Result<Vec<(String, bool)>, String> {
    const REFUSED: &str = "debug_start launches one program: no pipes, `&&`, `;`, \
                           redirections, `$`, globs or backquotes";
    let mut words = Vec::new();
    let mut word = String::new();
    let mut has = false;
    // No quote or backslash yet in this word; and whether its first `=`
    // came while that held.
    let mut plain = true;
    let mut assign: Option<bool> = None;
    let mut chars = command.trim().chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                has = true;
                plain = false;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => word.push(c),
                        None => return Err("a quote is not closed".to_owned()),
                    }
                }
            }
            '"' => {
                has = true;
                plain = false;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(c @ ('"' | '\\' | '$' | '`')) => word.push(c),
                            Some('\n') => {}
                            Some(c) => {
                                word.push('\\');
                                word.push(c);
                            }
                            None => return Err("a quote is not closed".to_owned()),
                        },
                        Some('$' | '`') => return Err(REFUSED.to_owned()),
                        Some(c) => word.push(c),
                        None => return Err("a quote is not closed".to_owned()),
                    }
                }
            }
            '\\' => match chars.next() {
                Some('\n') | None => return Err(REFUSED.to_owned()),
                Some(c) => {
                    has = true;
                    plain = false;
                    word.push(c);
                }
            },
            ' ' | '\t' => {
                if has {
                    words.push((std::mem::take(&mut word), assign == Some(true)));
                    has = false;
                    plain = true;
                    assign = None;
                }
            }
            '|' | '&' | ';' | '<' | '>' | '$' | '`' | '\n' | '*' | '?' | '[' | '(' | ')' | '{'
            | '}' | '~' | '#' => return Err(REFUSED.to_owned()),
            c => {
                has = true;
                if c == '=' && assign.is_none() {
                    assign = Some(plain);
                }
                word.push(c);
            }
        }
    }
    if has {
        words.push((word, assign == Some(true)));
    }
    Ok(words)
}

fn quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// Where a stopped program stands.
#[derive(Debug, Clone, Default)]
struct Stopped {
    thread: i64,
    reason: String,
    text: Option<String>,
}

#[derive(Debug, Clone)]
struct Breakpoint {
    line: u64,
    condition: Option<String>,
}

/// One agent session's debug session.
#[derive(Debug)]
struct Debugging {
    id: String,
    project: ProjectId,
    adapter: Adapter,
    cwd: PathBuf,
    /// The line it stands stopped at, once known (the editor's mark).
    at: Option<(PathBuf, u64)>,
    initialized: bool,
    stopped: Option<Stopped>,
    /// How it ended, once it did.
    ended: Option<String>,
    output: String,
    breakpoints: BTreeMap<PathBuf, Vec<Breakpoint>>,
    changes: watch::Sender<u64>,
}

impl Debugging {
    fn changed(&self) {
        self.changes.send_modify(|n| *n += 1);
    }
}

/// The agents' debug sessions, by agent session.
#[derive(Debug, Default)]
pub(crate) struct State(Mutex<Inner>);

#[derive(Debug, Default)]
struct Inner {
    last: u64,
    by_session: BTreeMap<SessionId, Debugging>,
}

impl State {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What an adapter says, kept on its session's state.
struct Sink {
    core: Core,
    session: SessionId,
    id: String,
}

impl Sink {
    fn with(&self, f: impl FnOnce(&mut Debugging)) {
        let project = {
            let mut state = self.core.debug_state().lock();
            let Some(d) = state.by_session.get_mut(&self.session) else {
                return;
            };
            if d.id != self.id {
                return;
            }
            f(d);
            if d.stopped.is_none() {
                d.at = None;
            }
            d.changed();
            d.project.clone()
        };
        changed(&self.core, project);
    }
}

impl DebugSink for Sink {
    fn event(&self, event: &str, body: Value) {
        match event {
            "initialized" => self.with(|d| d.initialized = true),
            "stopped" => self.with(|d| {
                d.stopped = Some(Stopped {
                    thread: body["threadId"].as_i64().unwrap_or(1),
                    reason: body["reason"].as_str().unwrap_or("paused").to_owned(),
                    text: body["text"]
                        .as_str()
                        .or(body["description"].as_str())
                        .map(|t| cut(t, MAX_VALUE)),
                });
            }),
            "continued" => self.with(|d| d.stopped = None),
            "output" => {
                let category = body["category"].as_str().unwrap_or("console");
                if matches!(category, "stdout" | "stderr" | "console")
                    && let Some(text) = body["output"].as_str()
                {
                    self.with(|d| keep_end(&mut d.output, text));
                }
            }
            "exited" => {
                let code = body["exitCode"].as_i64();
                self.with(|d| {
                    d.ended.get_or_insert_with(|| match code {
                        Some(code) => format!("The program ended with exit code {code}."),
                        None => "The program ended.".to_owned(),
                    });
                    d.stopped = None;
                });
            }
            "terminated" => self.with(|d| {
                d.ended
                    .get_or_insert_with(|| "The program ended.".to_owned());
                d.stopped = None;
            }),
            _ => {}
        }
    }

    fn ended(&self, stderr: String) {
        self.with(|d| {
            if d.ended.is_none() {
                let said = stderr.trim();
                let missing = said.contains("No module named debugpy")
                    || said.contains("lldb-dap is not installed");
                d.ended = Some(if missing {
                    format!("{}.", d.adapter.missing())
                } else if said.is_empty() {
                    "The debugger ended.".to_owned()
                } else {
                    format!(
                        "The debugger ended. It said:\n{}",
                        crate::untrusted::untrusted("debugger", &tail(said, OUTPUT_KEPT))
                    )
                });
            }
            d.stopped = None;
        });
    }
}

/// How a wait came out.
enum Outcome {
    Stopped(Stopped),
    Ended(String),
    Running,
}

impl Core {
    /// `debug_start`: launches `command` under its debug adapter with
    /// `breakpoints` placed, and answers when it first stops or ends.
    pub async fn debug_start(
        &self,
        caller: &ToolCaller,
        command: &str,
        description: &str,
        breakpoints: &[(String, u64, Option<String>)],
    ) -> Result<String> {
        if breakpoints.len() > MAX_BREAKPOINTS {
            return Err(bad("too many breakpoints"));
        }
        for (file, _, condition) in breakpoints {
            sizes(file, condition.as_deref())?;
        }
        // Checked before anything is asked: the person never sees a command
        // that cannot be debugged.
        let adapter = Launch::of(command.trim(), Path::new("/")).map_err(|why| bad(&why))?;
        // On a computer without a sandbox, what would be refused after the
        // decision is refused before the person is asked.
        let probe = Path::new("/ovra-probe");
        if self.sandbox().is_none()
            && !Launch::of(command.trim(), probe).is_ok_and(|l| l.own(probe))
        {
            return Err(forbidden(OWN_ONLY));
        }
        // Decided as the command itself; the adapter is what runs it.
        let (line, _host, boxed, _) = self
            .agent_command_as(
                caller,
                command,
                description,
                false,
                Some(&adapter.runs),
                None,
            )
            .await?;
        let cwd = line.cwd.clone();
        let launch = Launch::of(command.trim(), &cwd).map_err(|why| bad(&why))?;
        // Outside a sandbox `debug_eval` and conditions run code no rule
        // sees: only the task's own code is debugged there.
        if !boxed && !launch.own(&cwd) {
            return Err(forbidden(OWN_ONLY));
        }
        let mut placed: BTreeMap<PathBuf, Vec<Breakpoint>> = BTreeMap::new();
        for (file, line, condition) in breakpoints {
            placed
                .entry(inside(&cwd, file)?)
                .or_default()
                .push(Breakpoint {
                    line: *line,
                    condition: condition.clone(),
                });
        }
        self.debug_end(&caller.session).await;
        let (changes, mut seen) = watch::channel(0);
        let (id, old) = {
            let mut state = self.debug_state().lock();
            state.last += 1;
            let id = format!("ovra-debug-{}", state.last);
            let old = state.by_session.insert(
                caller.session.clone(),
                Debugging {
                    id: id.clone(),
                    project: caller.project.clone(),
                    adapter: launch.adapter,
                    cwd: cwd.clone(),
                    at: None,
                    initialized: false,
                    stopped: None,
                    ended: None,
                    output: String::new(),
                    breakpoints: placed.clone(),
                    changes,
                },
            );
            (id, old)
        };
        changed(self, caller.project.clone());
        // Another start of the same session won the race: its adapter ends.
        if let Some(old) = old {
            self.debuggers().stop(&old.id);
        }
        let sink = Arc::new(Sink {
            core: self.clone(),
            session: caller.session.clone(),
            id: id.clone(),
        });
        let debuggers = self.debuggers();
        if let Err(e) = debuggers.start(&id, line, sink) {
            self.debug_state().lock().by_session.remove(&caller.session);
            return Err(e);
        }
        // Another start of the session replaced this one before it started.
        let current = self
            .debug_state()
            .lock()
            .by_session
            .get(&caller.session)
            .is_some_and(|d| d.id == id);
        if !current {
            debuggers.stop(&id);
            return Err(conflict("another debug_start replaced this one"));
        }
        // The session stopped while the person was asked: it does not stay.
        // Checked after the insert, so a stop from now on ends it itself.
        let live = self
            .sessions()
            .find(&caller.session, |s| !s.stopping() && !s.status().is_ended())
            .unwrap_or(false);
        if !live {
            session_stopped(self, &caller.session);
            return Err(conflict("the session is not running"));
        }
        let setup = async {
            self.ask(
                &id,
                "initialize",
                json!({
                    "clientID": "ovra",
                    "clientName": "Ovra",
                    "adapterID": launch.adapter.id(),
                    "linesStartAt1": true,
                    "columnsStartAt1": true,
                    "pathFormat": "path",
                }),
                SETUP,
            )
            .await?;
            // Answered only once configuration is done.
            let launched = debuggers.request(&id, "launch", launch.arguments.clone());
            self.until(&caller.session, &mut seen, SETUP, |d| d.initialized)
                .await;
            for (file, lines) in &placed {
                self.place(&id, file, lines).await?;
            }
            self.ask(
                &id,
                "setExceptionBreakpoints",
                json!({"filters": []}),
                SETUP,
            )
            .await?;
            self.ask(&id, "configurationDone", json!({}), SETUP).await?;
            tokio::time::timeout(SETUP, launched)
                .await
                .map_err(|_| unavailable("the debugger did not launch the program in time"))?
        };
        if let Err(e) = setup.await {
            let why = self.debug_end(&caller.session).await;
            return Err(match why {
                Some(ended) if !ended.is_empty() => bad(&ended),
                _ => e,
            });
        }
        let outcome = self.outcome(&caller.session, &mut seen).await;
        self.answer(&caller.session, &id, outcome, "Started").await
    }

    /// `debug_break`: places (or with `remove`, takes away) a breakpoint
    /// in the running debug session.
    pub async fn debug_break(
        &self,
        caller: &ToolCaller,
        file: &str,
        line: u64,
        condition: Option<String>,
        remove: bool,
    ) -> Result<String> {
        sizes(file, condition.as_deref())?;
        let (id, path, lines) = {
            let mut state = self.debug_state().lock();
            let d = running(&mut state, &caller.session)?;
            let path = inside(&d.cwd, file)?;
            let count: usize = d.breakpoints.values().map(Vec::len).sum();
            let lines = d.breakpoints.entry(path.clone()).or_default();
            lines.retain(|b| b.line != line);
            if !remove {
                if count >= MAX_BREAKPOINTS {
                    return Err(bad("too many breakpoints"));
                }
                lines.push(Breakpoint { line, condition });
            }
            (d.id.clone(), path, lines.clone())
        };
        let placed = self.place(&id, &path, &lines).await?;
        changed(self, caller.project.clone());
        if remove {
            return Ok(format!("Removed the breakpoint at {file}:{line}."));
        }
        // The adapter answers in the order asked.
        let at = lines
            .iter()
            .position(|b| b.line == line)
            .and_then(|n| placed.get(n))
            .cloned();
        Ok(match at {
            Some(b) if b["verified"].as_bool() == Some(false) => format!(
                "The debugger could not place it at {file}:{line}{}.",
                b["message"]
                    .as_str()
                    .map(|m| format!(
                        ": {}",
                        crate::untrusted::untrusted("debugger", &cut(m, MAX_VALUE))
                    ))
                    .unwrap_or_default()
            ),
            Some(b) => match b["line"].as_u64() {
                Some(moved) if moved != line => {
                    format!("Placed it at {file}:{moved}, the nearest line with code.")
                }
                _ => format!("Placed it at {file}:{line}."),
            },
            None => format!("Placed it at {file}:{line}."),
        })
    }

    /// `debug_continue`: runs the stopped program on, or one `step`
    /// (`over`, `into`, `out`), and answers when it stops or ends.
    pub async fn debug_continue(&self, caller: &ToolCaller, step: Option<&str>) -> Result<String> {
        let command = match step {
            None => "continue",
            Some("over") => "next",
            Some("into") => "stepIn",
            Some("out") => "stepOut",
            Some(_) => return Err(bad("step is over, into, out or stop")),
        };
        let (id, stopped, mut seen) = {
            let mut state = self.debug_state().lock();
            let d = running(&mut state, &caller.session)?;
            let seen = d.changes.subscribe();
            d.at = None;
            (d.id.clone(), d.stopped.take(), seen)
        };
        seen.borrow_and_update();
        if let Some(stopped) = stopped {
            let asked = self
                .ask(&id, command, json!({"threadId": stopped.thread}), ASK)
                .await;
            if let Err(e) = asked {
                // Still where it was.
                if let Some(d) = self
                    .debug_state()
                    .lock()
                    .by_session
                    .get_mut(&caller.session)
                {
                    d.stopped.get_or_insert(stopped);
                }
                return Err(e);
            }
        } else if step.is_some() {
            return Err(conflict(
                "the program is running, not stopped: step only when it stopped",
            ));
        }
        let outcome = self.outcome(&caller.session, &mut seen).await;
        self.answer(&caller.session, &id, outcome, "Went on").await
    }

    /// `debug_stack`: the stopped thread's frames and the top frame's locals.
    pub async fn debug_stack(&self, caller: &ToolCaller, thread: Option<i64>) -> Result<String> {
        let (id, stopped, cwd, _) = self.stopped(&caller.session)?;
        let thread = thread.unwrap_or(stopped.thread);
        let frames = self.frames(&id, thread).await?;
        let mut out = format!("Thread {thread}, stopped ({}):\n", stopped.reason);
        for (n, frame) in frames.iter().enumerate() {
            out.push_str(&format!("#{n} {}\n", frame_text(frame, &cwd)));
        }
        if let Some(top) = frames.first().and_then(|f| f["id"].as_i64()) {
            let locals = self.locals(&id, top).await.unwrap_or_default();
            if !locals.is_empty() {
                out.push_str("Locals of #0:\n");
                for (name, value) in locals {
                    out.push_str(&format!("  {name} = {value}\n"));
                }
            }
        }
        Ok(crate::untrusted::untrusted("debugger", out.trim_end()))
    }

    /// `debug_eval`: evaluates `expression` in frame `frame` (0: the top)
    /// of the stopped thread.
    pub async fn debug_eval(
        &self,
        caller: &ToolCaller,
        expression: &str,
        frame: Option<usize>,
    ) -> Result<String> {
        if expression.trim().is_empty() || expression.len() > MAX_EVAL {
            return Err(bad("the expression is empty or too long"));
        }
        let (id, stopped, _, adapter) = self.stopped(&caller.session)?;
        // lldb-dap takes LLDB commands in the `repl` context: `watch` only
        // evaluates in the program.
        let context = match adapter {
            Adapter::Debugpy => "repl",
            Adapter::Lldb => "watch",
        };
        let frames = self.frames(&id, stopped.thread).await?;
        let frame_id = frames
            .get(frame.unwrap_or(0))
            .and_then(|f| f["id"].as_i64())
            .ok_or_else(|| bad("there is no such frame"))?;
        let body = self
            .ask(
                &id,
                "evaluate",
                json!({"expression": expression, "frameId": frame_id, "context": context}),
                ASK,
            )
            .await?;
        let result = body["result"].as_str().unwrap_or_default();
        Ok(crate::untrusted::untrusted(
            "debugger",
            &cut(result, MAX_EVAL),
        ))
    }

    /// `debug_continue` with step "stop": ends the debugged program and its
    /// adapter.
    pub async fn debug_stop(&self, caller: &ToolCaller) -> Result<String> {
        if !self
            .debug_state()
            .lock()
            .by_session
            .contains_key(&caller.session)
        {
            return Err(conflict("nothing is being debugged"));
        }
        self.debug_end(&caller.session).await;
        Ok("Stopped debugging.".to_owned())
    }

    /// Ends `session`'s debug session, if any: how it had ended, if it had.
    async fn debug_end(&self, session: &SessionId) -> Option<String> {
        let d = self.debug_state().lock().by_session.remove(session)?;
        changed(self, d.project.clone());
        if d.ended.is_none() {
            let _ = self
                .ask(
                    &d.id,
                    "disconnect",
                    json!({"terminateDebuggee": true}),
                    Duration::from_secs(2),
                )
                .await;
        }
        self.debuggers().stop(&d.id);
        d.ended
    }

    async fn ask(
        &self,
        id: &str,
        command: &str,
        arguments: Value,
        wait: Duration,
    ) -> Result<Value> {
        let answer = tokio::time::timeout(wait, self.debuggers().request(id, command, arguments))
            .await
            .map_err(|_| {
                unavailable(&format!("the debugger did not answer `{command}` in time"))
            })?;
        // What the adapter says of a refusal can be the program's words.
        answer.map_err(|e| match e.code {
            ErrorCode::BadRequest => bad(&crate::untrusted::untrusted(
                "debugger",
                &cut(&e.message, MAX_EVAL),
            )),
            _ => e,
        })
    }

    /// Sets `file`'s breakpoints to `lines`: what the adapter says of each.
    async fn place(&self, id: &str, file: &Path, lines: &[Breakpoint]) -> Result<Value> {
        let breakpoints: Vec<Value> = lines
            .iter()
            .map(|b| match &b.condition {
                Some(condition) => json!({"line": b.line, "condition": condition}),
                None => json!({"line": b.line}),
            })
            .collect();
        let body = self
            .ask(
                id,
                "setBreakpoints",
                json!({"source": {"path": file}, "breakpoints": breakpoints}),
                SETUP,
            )
            .await?;
        Ok(body["breakpoints"].clone())
    }

    async fn frames(&self, id: &str, thread: i64) -> Result<Vec<Value>> {
        let body = self
            .ask(
                id,
                "stackTrace",
                json!({"threadId": thread, "levels": FRAMES}),
                ASK,
            )
            .await?;
        Ok(body["stackFrames"].as_array().cloned().unwrap_or_default())
    }

    async fn locals(&self, id: &str, frame: i64) -> Result<Vec<(String, String)>> {
        let scopes = self
            .ask(id, "scopes", json!({"frameId": frame}), ASK)
            .await?;
        let scopes = scopes["scopes"].as_array().cloned().unwrap_or_default();
        let Some(reference) = scopes
            .iter()
            .find(|s| s["presentationHint"] == "locals")
            .or(scopes.first())
            .and_then(|s| s["variablesReference"].as_i64())
        else {
            return Ok(Vec::new());
        };
        let body = self
            .ask(
                id,
                "variables",
                json!({"variablesReference": reference}),
                ASK,
            )
            .await?;
        Ok(body["variables"]
            .as_array()
            .map(|all| {
                all.iter()
                    .take(LOCALS)
                    .map(|v| {
                        (
                            cut(v["name"].as_str().unwrap_or("?"), MAX_VALUE),
                            cut(v["value"].as_str().unwrap_or(""), MAX_VALUE),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    fn stopped(&self, session: &SessionId) -> Result<(String, Stopped, PathBuf, Adapter)> {
        let mut state = self.debug_state().lock();
        let d = running(&mut state, session)?;
        let stopped = d.stopped.clone().ok_or_else(|| {
            conflict("the program is running, not stopped; debug_continue waits for a stop")
        })?;
        Ok((d.id.clone(), stopped, d.cwd.clone(), d.adapter))
    }

    /// Waits until `f` holds for the session's debugging, it ends, or `wait`.
    async fn until(
        &self,
        session: &SessionId,
        seen: &mut watch::Receiver<u64>,
        wait: Duration,
        f: impl Fn(&Debugging) -> bool,
    ) {
        let check = || {
            self.debug_state()
                .lock()
                .by_session
                .get(session)
                .is_none_or(|d| d.ended.is_some() || f(d))
        };
        let _ = tokio::time::timeout(wait, async {
            while !check() {
                if seen.changed().await.is_err() {
                    break;
                }
            }
        })
        .await;
    }

    async fn outcome(&self, session: &SessionId, seen: &mut watch::Receiver<u64>) -> Outcome {
        self.until(session, seen, WAIT, |d| d.stopped.is_some())
            .await;
        let state = self.debug_state().lock();
        match state.by_session.get(session) {
            None => Outcome::Ended("Debugging was stopped.".to_owned()),
            Some(d) => match (&d.ended, &d.stopped) {
                (Some(ended), _) => Outcome::Ended(ended.clone()),
                (None, Some(stopped)) => Outcome::Stopped(stopped.clone()),
                (None, None) => Outcome::Running,
            },
        }
    }

    async fn answer(
        &self,
        session: &SessionId,
        id: &str,
        outcome: Outcome,
        did: &str,
    ) -> Result<String> {
        match outcome {
            Outcome::Stopped(stopped) => {
                let cwd = self
                    .debug_state()
                    .lock()
                    .by_session
                    .get(session)
                    .map(|d| d.cwd.clone())
                    .unwrap_or_default();
                let top = self.frames(id, stopped.thread).await.ok();
                let at = top.as_ref().and_then(|f| f.first()).and_then(|f| {
                    Some((
                        PathBuf::from(f["source"]["path"].as_str()?),
                        f["line"].as_u64()?,
                    ))
                });
                let project = {
                    let mut state = self.debug_state().lock();
                    state.by_session.get_mut(session).and_then(|d| {
                        let still = d.id == id && d.stopped.is_some();
                        still.then(|| {
                            d.at = at;
                            d.project.clone()
                        })
                    })
                };
                if let Some(project) = project {
                    changed(self, project);
                }
                let place = top
                    .as_ref()
                    .and_then(|f| f.first())
                    .map(|f| frame_text(f, &cwd))
                    .unwrap_or_else(|| "a place without source".to_owned());
                let why = stopped
                    .text
                    .map(|t| format!("{}: {t}", stopped.reason))
                    .unwrap_or(stopped.reason);
                Ok(format!(
                    "{did}; stopped at {} ({}), thread {}. debug_stack shows its frames and locals.",
                    crate::untrusted::untrusted("debugger", &place),
                    crate::untrusted::untrusted("debugger", &why),
                    stopped.thread
                ))
            }
            Outcome::Ended(ended) => {
                let output = self
                    .debug_state()
                    .lock()
                    .by_session
                    .get(session)
                    .map(|d| tail(&d.output, MAX_EVAL))
                    .unwrap_or_default();
                self.debug_end(session).await;
                let output = output.trim_end();
                if output.is_empty() {
                    return Ok(format!("{did}; {ended}"));
                }
                Ok(format!(
                    "{did}; {ended} Its last output:\n{}",
                    crate::untrusted::untrusted("debugger", output)
                ))
            }
            Outcome::Running => Ok(format!(
                "{did}; still running after {} s without a stop. debug_continue waits again; \
                 its step \"stop\" ends it.",
                WAIT.as_secs()
            )),
        }
    }
}

/// The agent session stopped: its debugging ends with it.
/// Whether `session`'s agent runs a debugger.
pub(super) fn debugs(core: &Core, session: &SessionId) -> bool {
    core.debug_state().lock().by_session.contains_key(session)
}

pub(crate) fn session_stopped(core: &Core, session: &SessionId) {
    let d = core.debug_state().lock().by_session.remove(session);
    let Some(d) = d else {
        return;
    };
    changed(core, d.project.clone());
    // Asked first to end the program: debugpy's may be in a process group
    // of its own, which killing the adapter's group leaves running.
    match tokio::runtime::Handle::try_current() {
        Ok(runtime) => {
            let core = core.clone();
            runtime.spawn(async move {
                if d.ended.is_none() {
                    let end = json!({"terminateDebuggee": true});
                    let _ = core
                        .ask(&d.id, "disconnect", end, Duration::from_secs(2))
                        .await;
                }
                core.debuggers().stop(&d.id);
            });
        }
        Err(_) => core.debuggers().stop(&d.id),
    }
}

/// Tells the person's window that the project's debug marks changed.
fn changed(core: &Core, project: ProjectId) {
    core.emit(DebugEvent::Changed { project });
}

pub(crate) fn handle(core: &Core, request: DebugRequest) -> Result<Response> {
    match request {
        DebugRequest::Marks { project } => {
            let state = core.debug_state().lock();
            let mut marks = Vec::new();
            for (session, d) in &state.by_session {
                if d.project != project || d.ended.is_some() {
                    continue;
                }
                let mut mark = |path: &Path, line: u64, stopped: bool| {
                    if let Some(file) = relative(&d.cwd, path) {
                        marks.push(DebugMark {
                            session: session.clone(),
                            file,
                            line,
                            stopped,
                        });
                    }
                };
                for (path, lines) in &d.breakpoints {
                    for b in lines {
                        mark(path, b.line, false);
                    }
                }
                if let Some((path, line)) = &d.at {
                    mark(path, *line, true);
                }
            }
            Ok(Response::Debug(DebugResponse::Marks { marks }))
        }
    }
}

/// `path` relative to `cwd`, `/` between parts; `None` outside it.
fn relative(cwd: &Path, path: &Path) -> Option<String> {
    let rest = path.strip_prefix(cwd).ok()?;
    let parts: Vec<String> = rest
        .components()
        .map(|c| match c {
            Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Option<_>>()?;
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn running<'a>(state: &'a mut Inner, session: &SessionId) -> Result<&'a mut Debugging> {
    let d = state
        .by_session
        .get_mut(session)
        .ok_or_else(|| conflict("nothing is being debugged; debug_start launches a program"))?;
    if let Some(ended) = &d.ended {
        return Err(conflict(&format!("{ended} debug_start launches it again")));
    }
    Ok(d)
}

/// `file` (relative to the session's folder, or absolute inside it).
fn inside(cwd: &Path, file: &str) -> Result<PathBuf> {
    let path = Path::new(file);
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    };
    let outside = path.components().any(|c| matches!(c, Component::ParentDir))
        || !path.starts_with(cwd)
        || file.chars().any(crate::untrusted::hides_text);
    if outside || file.is_empty() {
        return Err(bad("the file is not in the task's folder"));
    }
    Ok(path)
}

/// `name at file:line`, the file relative to `cwd` when under it.
fn frame_text(frame: &Value, cwd: &Path) -> String {
    let name = cut(frame["name"].as_str().unwrap_or("?"), MAX_VALUE);
    let Some(path) = frame["source"]["path"].as_str() else {
        return name;
    };
    let path = Path::new(path);
    let shown = path.strip_prefix(cwd).unwrap_or(path).display().to_string();
    match frame["line"].as_u64() {
        Some(line) => format!("{name} at {shown}:{line}"),
        None => format!("{name} in {shown}"),
    }
}

fn cut(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &text[..end])
}

fn tail(text: &str, max: usize) -> String {
    let mut from = text.len().saturating_sub(max);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    text[from..].to_owned()
}

fn keep_end(kept: &mut String, more: &str) {
    kept.push_str(more);
    if kept.len() > OUTPUT_KEPT * 2 {
        *kept = tail(kept, OUTPUT_KEPT);
    }
}

/// A breakpoint's file and condition within their limits.
fn sizes(file: &str, condition: Option<&str>) -> Result<()> {
    if file.len() > MAX_FILE || condition.is_some_and(|c| c.len() > MAX_EVAL) {
        return Err(bad("the file or condition is too long"));
    }
    Ok(())
}

fn forbidden(message: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::Forbidden, message)
}

fn bad(message: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, message)
}

fn conflict(message: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::Conflict, message)
}

fn unavailable(message: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::Unavailable, message)
}
