//! Ovra as the MCP client of a project's stdio servers
//! (`docs/specs/mcp-apps.md`, ADR 0041). `claude` gets each such server as
//! an `sdk` server of the same name; its `mcp_message`s come here, and the
//! relay passes them to the server process Ovra started, so that Ovra sees
//! what `claude -p` keeps to itself: the tools' `_meta.ui`, results with
//! `structuredContent`, and a connection a server's screen calls through.
//!
//! One connection carries `claude`'s requests and Ovra's own: every request
//! gets an id of the relay's, mapped back to its caller's when the answer
//! comes. Requests from the server: `roots/list` is answered with the work
//! folder, anything else refused; its notifications are dropped.

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ovra_core::services::CommandLine;
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot, watch};

/// The UI extension (`io.modelcontextprotocol/ui`, stable 2026-01-26).
pub(crate) const UI_EXTENSION: &str = "io.modelcontextprotocol/ui";
/// The only kind of screen Ovra draws.
pub(crate) const UI_MIME: &str = "text/html;profile=mcp-app";
/// How long the server may take to answer `initialize` (an `npx -y`
/// download first).
const START_TIMEOUT: Duration = Duration::from_secs(60);
/// The protocol version Ovra asks for; the server answers with its own.
const PROTOCOL_VERSION: &str = "2025-06-18";
/// Lines waiting to be written to the server; a server that does not read
/// its input is not read either once this many wait.
const QUEUE: usize = 64;
/// A line longer than this from the server ends the connection.
const MAX_LINE: usize = 16 * 1024 * 1024;
/// How long a request of Ovra's own (a screen's page, a screen's call)
/// may wait for the server.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// A screen's HTML larger than this is not shown (the core's limit too).
const MAX_HTML: usize = 2 * 1024 * 1024;
/// Finished calls with a screen kept until `claude`'s hook names them.
const FINISHED: usize = 16;
/// A finished call's result or input larger than this is not kept.
const MAX_KEPT: usize = 1024 * 1024;

/// What a tool's `_meta.ui` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ToolUi {
    /// Its screen (`ui://...`), if it has one.
    pub(crate) screen: Option<String>,
    /// The agent may see and call it.
    pub(crate) model: bool,
    /// A screen of this server may call it.
    pub(crate) app: bool,
}

impl ToolUi {
    fn of(tool: &Value) -> Self {
        let ui = tool.pointer("/_meta/ui");
        let screen = ui
            .and_then(|ui| ui.get("resourceUri"))
            .or_else(|| tool.pointer("/_meta/ui~1resourceUri"))
            .and_then(Value::as_str)
            .filter(|uri| uri.starts_with("ui://"))
            .map(str::to_owned);
        let visibility = ui
            .and_then(|ui| ui.get("visibility"))
            .and_then(Value::as_array);
        let has =
            |who: &str| visibility.is_none_or(|list| list.iter().any(|v| v.as_str() == Some(who)));
        Self {
            screen,
            model: has("model"),
            app: has("app"),
        }
    }
}

#[derive(Default)]
struct State {
    next: u64,
    waiting: HashMap<u64, oneshot::Sender<Value>>,
    tools: HashMap<String, ToolUi>,
    /// The tools the person turned off: no screen calls them either.
    off: HashSet<String>,
    /// Calls of tools with a screen that finished, newest last.
    finished: VecDeque<Finished>,
    /// Why the connection is gone, once it is.
    closed: Option<String>,
}

/// An id waiting for its answer; forgotten when its caller stops waiting.
struct Waiting<'a> {
    state: &'a Mutex<State>,
    id: u64,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        lock(self.state).waiting.remove(&self.id);
    }
}

/// A call of a tool with a screen that finished: what its screen shows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Finished {
    pub(crate) tool: String,
    pub(crate) input: Value,
    /// The server's `tools/call` result.
    pub(crate) result: Value,
    /// Its screen's `ui://` resource.
    pub(crate) screen: String,
}

/// The connection to one server. Cheap to clone.
#[derive(Clone)]
pub(crate) struct Relay {
    to_server: mpsc::Sender<String>,
    state: Arc<Mutex<State>>,
    /// The server's `initialize` result once it answered; `Err` if it
    /// never will.
    started: watch::Receiver<Option<Result<Value, String>>>,
}

impl std::fmt::Debug for Relay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Relay").finish_non_exhaustive()
    }
}

/// A JSON-RPC error answer to `id`.
fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

impl Relay {
    /// Talks to a server over `reader` and `writer` (its stdout and stdin)
    /// and starts the connection: Ovra's own `initialize`, with the UI
    /// extension and roots, then `notifications/initialized`. `root` is the
    /// session's work folder.
    pub(crate) fn over(
        reader: impl AsyncBufRead + Unpin + Send + 'static,
        writer: impl AsyncWrite + Unpin + Send + 'static,
        root: &Path,
    ) -> Self {
        let (to_server, lines) = mpsc::channel(QUEUE);
        let (set_started, started) = watch::channel(None);
        let relay = Self {
            to_server,
            state: Arc::default(),
            started,
        };
        tokio::spawn(write_lines(writer, lines));
        tokio::spawn(relay.clone().read(reader, roots(root)));
        let starting = relay.clone();
        tokio::spawn(async move {
            let params = json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {
                    "roots": {},
                    "extensions": {UI_EXTENSION: {"mimeTypes": [UI_MIME]}},
                },
                "clientInfo": {"name": "ovra", "version": env!("CARGO_PKG_VERSION")},
            });
            let answer =
                tokio::time::timeout(START_TIMEOUT, starting.request("initialize", params))
                    .await
                    .unwrap_or_else(|_| Err("the server did not start within 60 s".to_owned()));
            if answer.is_ok() {
                starting
                    .send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))
                    .await;
            }
            let _ = set_started.send(Some(answer));
        });
        relay
    }

    /// A server that could not start: every message is answered with why.
    pub(crate) fn failed(why: String) -> Self {
        let (to_server, _) = mpsc::channel(1);
        let (_, started) = watch::channel(Some(Err(why.clone())));
        let state = State {
            closed: Some(why),
            ..State::default()
        };
        Self {
            to_server,
            state: Arc::new(Mutex::new(state)),
            started,
        }
    }

    /// Sends a request of Ovra's own and waits for its result; the error
    /// is the server's message, or why there is no answer.
    pub(crate) async fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        let answer = self
            .ask(json!({"method": method, "params": params}))
            .await?;
        match answer.get("error") {
            Some(error) => Err(error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("the server refused it")
                .to_owned()),
            None => Ok(answer.get("result").cloned().unwrap_or(Value::Null)),
        }
    }

    /// What `_meta.ui` said of `tool` in the last `tools/list`.
    pub(crate) fn tool(&self, tool: &str) -> Option<ToolUi> {
        lock(&self.state).tools.get(tool).cloned()
    }

    /// Answers one message `claude` sent the server (`None` for a
    /// notification), as the server would, but without the tools that
    /// are only for its screens.
    pub(crate) async fn answer_claude(&self, message: Value) -> Option<Value> {
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let Some(id) = message.get("id").cloned() else {
            // Ovra said `initialized` itself; a cancel names an id the
            // server never saw.
            return None;
        };
        let started = self.started().await;
        let reply = |result: Result<Value, String>| match result {
            Ok(answer) => {
                let mut answer = answer;
                answer["id"] = id.clone();
                answer
            }
            Err(message) => error(&id, -32603, &message),
        };
        match (method, started) {
            (_, Err(why)) => Some(error(&id, -32603, &why)),
            ("initialize", Ok(result)) => {
                Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
            }
            ("tools/call", Ok(_)) => {
                let name = message.pointer("/params/name").and_then(Value::as_str);
                if name
                    .and_then(|name| self.tool(name))
                    .is_some_and(|ui| !ui.model)
                {
                    return Some(error(&id, -32602, "this tool is only for its screen"));
                }
                let answer = self.ask(forwarded(&message)).await;
                if let (Some(name), Ok(answer)) = (name, &answer) {
                    self.finished(name, &message, answer);
                }
                Some(reply(answer))
            }
            ("tools/list", Ok(_)) => {
                let mut answer = self.ask(forwarded(&message)).await;
                if let Ok(answer) = &mut answer {
                    self.listed(answer);
                }
                Some(reply(answer))
            }
            (_, Ok(_)) => Some(reply(self.ask(forwarded(&message)).await)),
        }
    }

    /// Keeps a finished call of `name` if its tool has a screen and the
    /// server answered without an error.
    fn finished(&self, name: &str, message: &Value, answer: &Value) {
        let Some(screen) = self.tool(name).and_then(|ui| ui.screen) else {
            return;
        };
        let Some(result) = answer.get("result").filter(|r| {
            answer.get("error").is_none() && r.get("isError") != Some(&Value::Bool(true))
        }) else {
            return;
        };
        let input = message
            .pointer("/params/arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        // The core passes no more to a screen; larger calls show none.
        let size = |v: &Value| serde_json::to_vec(v).map_or(usize::MAX, |b| b.len());
        if size(result) > MAX_KEPT || size(&input) > MAX_KEPT {
            return;
        }
        let mut state = lock(&self.state);
        if state.finished.len() >= FINISHED {
            state.finished.pop_front();
        }
        state.finished.push_back(Finished {
            tool: name.to_owned(),
            input,
            result: result.clone(),
            screen,
        });
    }

    /// The finished call of `tool` with `input` that `claude`'s hook
    /// names, taken once.
    pub(crate) fn take_finished(&self, tool: &str, input: &Value) -> Option<Finished> {
        let mut state = lock(&self.state);
        let at = state
            .finished
            .iter()
            .position(|f| f.tool == tool && f.input == *input)?;
        state.finished.remove(at)
    }

    /// Requests of Ovra's own still waiting for their answers.
    #[cfg(test)]
    pub(crate) fn waiting(&self) -> usize {
        lock(&self.state).waiting.len()
    }

    /// The person's switches: `off` tools are not called by screens.
    pub(crate) fn turn_off(&self, off: &[String]) {
        lock(&self.state).off = off.iter().cloned().collect();
    }

    /// `finished`'s screen: its HTML and its `_meta.ui`, read from the
    /// server (`text/html;profile=mcp-app` only, at most 2 MiB).
    pub(crate) async fn page(&self, finished: &Finished) -> Result<(String, Value), String> {
        let read = self.request("resources/read", json!({"uri": finished.screen}));
        let answer = tokio::time::timeout(REQUEST_TIMEOUT, read)
            .await
            .map_err(|_| "the server did not send its screen in time".to_owned())??;
        let content = answer
            .get("contents")
            .and_then(Value::as_array)
            .and_then(|all| {
                all.iter().find(|c| {
                    c.get("uri").and_then(Value::as_str) == Some(finished.screen.as_str())
                })
            })
            .ok_or_else(|| "the server sent no screen".to_owned())?;
        if content.get("mimeType").and_then(Value::as_str) != Some(UI_MIME) {
            return Err("the screen is not an MCP App page".to_owned());
        }
        let html = content
            .get("text")
            .and_then(Value::as_str)
            .ok_or_else(|| "the screen has no text".to_owned())?;
        if html.len() > MAX_HTML {
            return Err("the screen is too large".to_owned());
        }
        let meta = content.pointer("/_meta/ui").cloned().unwrap_or(Value::Null);
        Ok((html.to_owned(), meta))
    }

    async fn started(&self) -> Result<Value, String> {
        let mut started = self.started.clone();
        match started.wait_for(Option::is_some).await {
            Ok(value) => value
                .clone()
                .unwrap_or_else(|| Err("not started".to_owned())),
            Err(_) => Err("the server is gone".to_owned()),
        }
    }

    /// Keeps what a `tools/list` page says of each tool and leaves out
    /// the tools the agent may not see.
    fn listed(&self, answer: &mut Value) {
        let Some(tools) = answer
            .pointer_mut("/result/tools")
            .and_then(Value::as_array_mut)
        else {
            return;
        };
        let mut state = lock(&self.state);
        for tool in tools.iter() {
            if let Some(name) = tool.get("name").and_then(Value::as_str) {
                state.tools.insert(name.to_owned(), ToolUi::of(tool));
            }
        }
        tools.retain(|tool| ToolUi::of(tool).model);
    }

    /// Sends a request with an id of the relay's and waits for the whole
    /// answer (with that id).
    async fn ask(&self, mut message: Value) -> Result<Value, String> {
        let (answer, wait) = oneshot::channel();
        let id = {
            let mut state = lock(&self.state);
            if let Some(why) = &state.closed {
                return Err(why.clone());
            }
            state.next += 1;
            let id = state.next;
            state.waiting.insert(id, answer);
            message["jsonrpc"] = json!("2.0");
            message["id"] = json!(format!("ovra-{id}"));
            id
        };
        // A caller that stops waiting (a timeout) takes its id back.
        let _waiting = Waiting {
            state: &self.state,
            id,
        };
        self.send(&message).await;
        wait.await.map_err(|_| self.why_closed())
    }

    fn why_closed(&self) -> String {
        lock(&self.state)
            .closed
            .clone()
            .unwrap_or_else(|| "the server is gone".to_owned())
    }

    async fn send(&self, message: &Value) {
        let _ = self.to_server.send(message.to_string()).await;
    }

    async fn read(self, mut reader: impl AsyncBufRead + Unpin, roots: Value) {
        let mut line = String::new();
        let why = loop {
            line.clear();
            match (&mut reader)
                .take(MAX_LINE as u64)
                .read_line(&mut line)
                .await
            {
                Ok(0) => break "the server closed".to_owned(),
                Ok(_) if !line.ends_with('\n') && line.len() >= MAX_LINE => {
                    break "the server sent a line too long".to_owned();
                }
                Ok(_) => {}
                Err(e) => break format!("could not read the server: {e}"),
            }
            let Ok(message) = serde_json::from_str::<Value>(line.trim()) else {
                // Some servers log to stdout: not ours to read.
                continue;
            };
            self.received(message, &roots).await;
        };
        let waiting = {
            let mut state = lock(&self.state);
            state.closed = Some(why);
            std::mem::take(&mut state.waiting)
        };
        drop(waiting);
    }

    async fn received(&self, message: Value, roots: &Value) {
        let id = message.get("id").cloned();
        match (message.get("method").and_then(Value::as_str), id) {
            // A request of the server's own.
            (Some(method), Some(id)) => {
                let answer = match method {
                    "roots/list" => json!({"jsonrpc": "2.0", "id": id, "result": roots}),
                    "ping" => json!({"jsonrpc": "2.0", "id": id, "result": {}}),
                    _ => error(&id, -32601, "Ovra does not do this for MCP servers"),
                };
                self.send(&answer).await;
            }
            (Some(_), None) => {}
            (None, Some(id)) => {
                let ours = id
                    .as_str()
                    .and_then(|id| id.strip_prefix("ovra-"))
                    .and_then(|n| n.parse::<u64>().ok());
                let waiting = ours.and_then(|n| lock(&self.state).waiting.remove(&n));
                if let Some(waiting) = waiting {
                    let _ = waiting.send(message);
                }
            }
            (None, None) => {}
        }
    }
}

impl ovra_core::services::ScreenServer for Relay {
    fn screen_may_call(&self, tool: &str) -> bool {
        !lock(&self.state).off.contains(tool) && self.tool(tool).is_some_and(|ui| ui.app)
    }

    fn call<'a>(
        &'a self,
        method: &'a str,
        params: Value,
    ) -> ovra_core::services::BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            tokio::time::timeout(REQUEST_TIMEOUT, self.request(method, params))
                .await
                .map_err(|_| "the server did not answer in time".to_owned())?
        })
    }
}

/// The servers Ovra started for one session, by name; dropped with the
/// session, which ends each with what it started.
#[derive(Default)]
pub(crate) struct Servers {
    relays: HashMap<String, Relay>,
    processes: Vec<crate::tree::Owned>,
}

impl std::fmt::Debug for Servers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.relays.keys()).finish()
    }
}

impl Servers {
    pub(crate) fn add(&mut self, name: String, relay: Relay, process: Option<crate::tree::Owned>) {
        self.relays.insert(name, relay);
        self.processes.extend(process);
    }

    pub(crate) fn get(&self, name: &str) -> Option<&Relay> {
        self.relays.get(name)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.relays.is_empty()
    }

    /// The servers and tools an MCP tool name (`mcp__<server>__<tool>`)
    /// can name among these: more than one when a server's name holds
    /// `__` (`a` and `a__b`).
    pub(crate) fn named(&self, name: &str) -> Vec<(&str, &Relay, String)> {
        let Some(rest) = name.strip_prefix("mcp__") else {
            return Vec::new();
        };
        self.relays
            .iter()
            .filter_map(|(server, relay)| {
                let tool = rest.strip_prefix(server.as_str())?.strip_prefix("__")?;
                Some((server.as_str(), relay, tool.to_owned()))
            })
            .collect()
    }
}

/// Whether Ovra starts `server` and relays it, rather than `claude`: a
/// stdio server that is not one of Ovra's own (`ovra`, an extension's) and
/// names no `${VAR}` (the person's own servers may, `docs/specs/
/// person-env.md`; `claude` fills those in).
pub(crate) fn relayed(server: &ovra_core::services::ProjectServer) -> bool {
    is_stdio(&server.definition)
        && server.name != crate::wire::IDE_SERVER
        && !server.name.starts_with(ovra_core::ext::EXT_SERVER_PREFIX)
        && !server.definition.to_string().contains("${")
}

/// `line` as Ovra starts it. On unix the program is found where `claude`
/// would have found it: inside the sandbox, on its `PATH`, through
/// `/usr/bin/env` (so the sandbox shows no more of the computer for it
/// than before, ADR 0041); a name `env` would read as an option or a
/// variable is refused. On Windows a bare name is found on `path` (the
/// login shell's) with `.exe`, `.cmd` or `.bat`, a relative one in `cwd`.
pub(crate) fn runnable(
    mut line: CommandLine,
    cwd: &Path,
    path: &std::ffi::OsStr,
) -> Result<CommandLine, String> {
    let name = line.program.to_string_lossy().into_owned();
    if cfg!(windows) {
        line.program =
            resolve(&line.program, cwd, path).ok_or_else(|| format!("{name} is not installed"))?;
        return Ok(line);
    }
    if name.is_empty() || name.starts_with('-') || name.contains('=') {
        return Err(format!("{name} is not a command"));
    }
    line.args.insert(0, OsString::from(name));
    line.program = PathBuf::from("/usr/bin/env");
    Ok(line)
}

fn resolve(program: &Path, cwd: &Path, path: &std::ffi::OsStr) -> Option<PathBuf> {
    if program.is_absolute() {
        return Some(program.to_path_buf());
    }
    if program.components().count() > 1 {
        return Some(cwd.join(program));
    }
    std::env::split_paths(path)
        .filter(|dir| dir.is_absolute())
        .flat_map(|dir| {
            [".exe", ".cmd", ".bat", ""].into_iter().map(move |suffix| {
                let mut name = program.as_os_str().to_owned();
                name.push(suffix);
                dir.join(name)
            })
        })
        .find(|candidate| candidate.is_file())
}

/// A server `claude` would start itself (`command`, no other `type`).
pub(crate) fn is_stdio(definition: &Value) -> bool {
    definition.get("command").and_then(Value::as_str).is_some()
        && definition
            .get("type")
            .is_none_or(|kind| kind.as_str() == Some("stdio"))
}

/// The command line of a stdio server's `definition`, in `cwd`, before a
/// sandbox wraps it: its literal `env` entries set as `claude` would set
/// them, none with `${...}` (never expanded, `docs/specs/project-mcp.md`).
pub(crate) fn line(definition: &Value, cwd: &Path) -> Option<CommandLine> {
    if !is_stdio(definition) {
        return None;
    }
    let text = |v: &Value| v.as_str().map(str::to_owned);
    let program = text(&definition["command"])?;
    let args = match definition.get("args") {
        None => Vec::new(),
        Some(args) => args
            .as_array()?
            .iter()
            .map(|a| text(a).map(OsString::from))
            .collect::<Option<Vec<_>>>()?,
    };
    let env = definition
        .get("env")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(name, value)| Some((name, text(value)?)))
        // A backstop: [`relayed`] already leaves such servers to `claude`.
        .filter(|(name, value)| !name.contains("${") && !value.contains("${"))
        .map(|(name, value)| (OsString::from(name), Some(OsString::from(value))))
        .collect();
    Some(CommandLine {
        program: PathBuf::from(program),
        args,
        env,
        cwd: cwd.to_path_buf(),
    })
}

/// `message` with only what the server needs: its method and params.
fn forwarded(message: &Value) -> Value {
    let mut out = json!({"method": message.get("method").cloned().unwrap_or(Value::Null)});
    if let Some(params) = message.get("params") {
        out["params"] = params.clone();
    }
    out
}

fn roots(root: &Path) -> Value {
    let uri = url_of(root);
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    json!({"roots": [{"uri": uri, "name": name}]})
}

/// `file://` URL of an absolute path, with what a URL may not hold escaped.
fn url_of(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from(if text.starts_with('/') {
        "file://"
    } else {
        "file:///"
    });
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~:".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

async fn write_lines(mut writer: impl AsyncWrite + Unpin, mut lines: mpsc::Receiver<String>) {
    while let Some(line) = lines.recv().await {
        let line = line + "\n";
        if writer.write_all(line.as_bytes()).await.is_err() || writer.flush().await.is_err() {
            return;
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
pub(crate) mod tests;
