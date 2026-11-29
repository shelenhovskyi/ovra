//! Ovra's IDE tools for an ACP agent (`docs/specs/more-agents.md`, step 7).
//!
//! The agent gets one stdio MCP server in `session/new`: Ovra's own program
//! as `--ovra-mcp-bridge <socket>`, which it starts inside its sandbox. The
//! bridge relays lines between its stdio and a Unix socket in a folder of
//! the session's own, which only that session's sandbox has bound. Its
//! first line is the session's random token; the server answers nothing on
//! a connection without it. Every message then goes to the core as this
//! session, with its role (`AgentHost::call_ide`), as Claude's do.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::unix::fs::DirBuilderExt as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ovra_core::services::{AgentHost, BoxFuture, ToolRole};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;
use tokio::sync::{Semaphore, mpsc};
use tokio::task::{JoinHandle, JoinSet};

/// The argument that makes Ovra's program the bridge.
pub(crate) const FLAG: &str = "--ovra-mcp-bridge";
/// The variable that gives the bridge its session's token.
pub(crate) const TOKEN_VAR: &str = "OVRA_MCP_TOKEN";
/// The name the agent knows the server by.
const NAME: &str = "ovra";
/// The longest line the server reads; a longer one ends the connection.
const MAX_LINE: u64 = 4 << 20;
/// Connections at once; one more is closed. An agent needs one.
const MAX_CONNECTIONS: usize = 8;
/// Calls at once on one connection.
const MAX_CALLS: usize = 16;
/// How long a connection has to send its token.
const TOKEN_WAIT: std::time::Duration = std::time::Duration::from_secs(10);
/// The longest socket path `bind` takes on every Unix (`sun_path`, its
/// closing NUL left out).
const MAX_SOCKET_PATH: usize = 103;
/// What the socket's path adds to its base: `/ovra-mcp-<16 hex>/s`.
const SOCKET_SUFFIX: usize = "/ovra-mcp-".len() + 16 + "/s".len();

/// Call first in `main`: started as an agent's MCP bridge, this process
/// relays its stdio to the session's socket and exits.
pub fn mcp_bridge_if_asked() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(FLAG.as_ref()) {
        return;
    }
    let socket = args.next().map(PathBuf::from).unwrap_or_default();
    let token = std::env::var(TOKEN_VAR).unwrap_or_default();
    let code = match relay(&socket, &token, std::io::stdin(), std::io::stdout()) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("ovra MCP bridge: {e}");
            1
        }
    };
    std::process::exit(code);
}

/// Sends `token`, then copies `input` to the socket and the socket to
/// `output` until the socket closes.
fn relay(
    socket: &Path,
    token: &str,
    mut input: impl Read + Send + 'static,
    mut output: impl Write,
) -> std::io::Result<()> {
    let stream = std::os::unix::net::UnixStream::connect(socket)?;
    let mut to = stream.try_clone()?;
    to.write_all(format!("{token}\n").as_bytes())?;
    std::thread::spawn(move || {
        let _ = std::io::copy(&mut input, &mut to);
        let _ = to.shutdown(std::net::Shutdown::Write);
    });
    std::io::copy(&mut &stream, &mut output)?;
    output.flush()
}

/// One session's server: its folder and socket, removed when dropped.
#[derive(Debug)]
pub(crate) struct Bridge {
    dir: PathBuf,
    socket: PathBuf,
    token: String,
    task: JoinHandle<()>,
}

impl Bridge {
    /// Listens in a new private folder for the session behind `host`.
    pub(crate) fn start(role: ToolRole, host: AgentHost) -> std::io::Result<Self> {
        Self::listen(Arc::new(move |message| {
            let host = host.clone();
            Box::pin(async move { host.call_ide(role, message).await })
        }))
    }

    /// Listens in a new private folder, answering with `call`.
    fn listen(call: Call) -> std::io::Result<Self> {
        let name = format!("ovra-mcp-{}", hex(&rand::random::<[u8; 8]>()));
        let dir = base(std::env::temp_dir()).join(name);
        std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
        let socket = dir.join("s");
        let listener = match UnixListener::bind(&socket) {
            Ok(listener) => listener,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                return Err(e);
            }
        };
        let token = hex(&rand::random::<[u8; 32]>());
        let task = tokio::spawn(serve(listener, token.clone(), call));
        Ok(Self {
            dir,
            socket,
            token,
            task,
        })
    }

    /// The folder the session's sandbox binds, read-only.
    pub(crate) fn dir(&self) -> &Path {
        &self.dir
    }

    /// The server for `session/new`, started as `program`.
    pub(crate) fn server(&self, program: &Path) -> Value {
        let arg = |s: OsString| s.to_string_lossy().into_owned();
        json!({
            "name": NAME,
            "command": arg(program.as_os_str().to_owned()),
            "args": [FLAG, arg(self.socket.as_os_str().to_owned())],
            "env": [{"name": TOKEN_VAR, "value": self.token}],
        })
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.task.abort();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The temporary folder, or `/tmp` when a socket under it would be too
/// long to bind (a deep `TMPDIR`, as some tools set).
fn base(tmp: PathBuf) -> PathBuf {
    if tmp.as_os_str().len() + SOCKET_SUFFIX > MAX_SOCKET_PATH {
        return PathBuf::from("/tmp");
    }
    tmp
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether `a` and `b` are equal, in a time that does not depend on where
/// they differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

/// What answers one message: the core, as the session.
type Call = Arc<dyn Fn(Value) -> BoxFuture<'static, Option<Value>> + Send + Sync>;

async fn serve(listener: UnixListener, token: String, call: Call) {
    // Owned here, so aborting the server drops every connection with it.
    let mut connections = JoinSet::new();
    while let Ok((stream, _)) = listener.accept().await {
        while connections.try_join_next().is_some() {}
        if connections.len() >= MAX_CONNECTIONS {
            continue;
        }
        let (read, write) = stream.into_split();
        connections.spawn(connection(read, write, token.clone(), call.clone()));
    }
}

/// One connection: the token first, then one JSON-RPC message per line,
/// each answered as it finishes, at most [`MAX_CALLS`] at once.
async fn connection(
    read: impl AsyncRead + Unpin,
    mut write: impl tokio::io::AsyncWrite + Unpin + Send + 'static,
    token: String,
    call: Call,
) {
    let mut read = BufReader::new(read);
    match tokio::time::timeout(TOKEN_WAIT, line(&mut read)).await {
        Ok(Some(first)) if same(first.trim_end().as_bytes(), token.as_bytes()) => {}
        _ => return,
    }
    // Owned here too: the calls and the writer end with the connection.
    let mut tasks = JoinSet::new();
    let (out, mut replies) = mpsc::channel::<Value>(MAX_CALLS);
    tasks.spawn(async move {
        while let Some(reply) = replies.recv().await {
            let mut text = reply.to_string();
            text.push('\n');
            if write.write_all(text.as_bytes()).await.is_err() {
                return;
            }
        }
    });
    let calls = Arc::new(Semaphore::new(MAX_CALLS));
    while let Some(text) = line(&mut read).await {
        while tasks.try_join_next().is_some() {}
        let Ok(message) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        // Reads no more while as many calls run: the agent waits, not Ovra.
        let Ok(permit) = calls.clone().acquire_owned().await else {
            return;
        };
        let (call, out) = (call.clone(), out.clone());
        tasks.spawn(async move {
            if let Some(reply) = call(message).await {
                let _ = out.send(reply).await;
            }
            drop(permit);
        });
    }
    drop(out);
    while tasks.join_next().await.is_some() {}
}

/// The next line, or `None` at the end, on an error or past [`MAX_LINE`].
async fn line(read: &mut (impl tokio::io::AsyncBufRead + Unpin)) -> Option<String> {
    let mut buf = Vec::new();
    let n = read.take(MAX_LINE).read_until(b'\n', &mut buf).await.ok()?;
    if n == 0 || (buf.last() != Some(&b'\n') && n as u64 == MAX_LINE) {
        return None;
    }
    String::from_utf8(buf).ok()
}

#[cfg(test)]
mod tests;
