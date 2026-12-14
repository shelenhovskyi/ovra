//! The control socket (`run/control.sock`, `docs/specs/control-socket.md`):
//! how a maintenance agent of the person (Claude Code in their terminal,
//! `just ctl`) reads and tidies the running Ovra without pressing on its
//! window. One JSON line per request, one per answer, as the page's
//! frames. Only [`allowed`] core requests and the [`Action`]s pass: reading
//! the list, stopping, archiving, closing a project's block, restarting.
//! Nothing answers approvals, starts agents, changes access or touches
//! secrets. Security code.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use ovra_core::protocol::agents::{AgentsRequest, SessionId};
use ovra_core::protocol::info::InfoRequest;
use ovra_core::protocol::orchestration::OrchestrationRequest;
use ovra_core::protocol::projects::{ProjectId, ProjectsRequest};
use ovra_core::protocol::review::ReviewRequest;
use ovra_core::protocol::{ErrorCode, ProtocolError, Request};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::Semaphore;

use super::peer::{self, Expect};
use super::{Private, bind_at};

/// The control socket in `run/`.
pub const SOCKET: &str = "control.sock";
/// The longest request line; requests are small.
const LINE_MAX: usize = 64 * 1024;
/// How long a connection may wait between its requests.
const QUIET_MAX: Duration = Duration::from_secs(30);
/// Connections served at once; more are told Ovra is busy.
const AT_ONCE: usize = 4;

/// What the control socket does besides passing [`allowed`] requests to
/// the core: what the person does in the window, done by the window.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "method", content = "params", deny_unknown_fields)]
pub enum Action {
    /// The task's Archive: it leaves the list for Earlier tasks. A working
    /// task is not archived; stop it first.
    #[serde(rename = "control.archive")]
    Archive { session: SessionId },
    /// Back in the list from Earlier tasks.
    #[serde(rename = "control.unarchive")]
    Unarchive { session: SessionId },
    /// A project block's Close project: its files and tasks stay.
    #[serde(rename = "control.close_project")]
    CloseProject { project: ProjectId },
    /// Quits Ovra and starts it again, the build now on disk. While agents
    /// work only with `even_if_working`: they stop, and go on after.
    #[serde(rename = "control.restart")]
    Restart {
        #[serde(default)]
        even_if_working: bool,
    },
}

/// A future the control's owner returns.
pub type Answer<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Who serves the control socket: Ovra's window.
pub trait Control: Send + Sync + 'static {
    /// Ovra's own processes, the window's and the core's: a peer that runs
    /// under one of them is one of its agents and is refused.
    fn own_pids(&self) -> Vec<i32>;
    /// Hands an allowed request frame (`id`, `method`, `params`) to the
    /// core and returns its reply frame.
    fn core(&self, frame: String) -> Answer<'_, String>;
    /// Does `action`; the error is said to the client as it is.
    fn act(&self, action: Action) -> Answer<'_, Result<Value, String>>;
}

/// Whether the control socket passes `request` to the core: reading the
/// projects, tasks and reviews, and stopping a task or an agent. Anything
/// not named here is refused, new requests too.
pub fn allowed(request: &Request) -> bool {
    matches!(
        request,
        Request::Info(InfoRequest::Get)
            | Request::Projects(ProjectsRequest::List | ProjectsRequest::Shown)
            | Request::Agents(AgentsRequest::List { .. } | AgentsRequest::Stop { .. })
            | Request::Orchestration(
                OrchestrationRequest::List { .. } | OrchestrationRequest::Stop { .. }
            )
            | Request::Review(ReviewRequest::List { .. })
    )
}

/// Binds the control socket in `run`, this user's alone; callable outside
/// a Tokio runtime, unlike [`serve`].
pub fn bind(run: &Private) -> anyhow::Result<std::os::unix::net::UnixListener> {
    bind_at(run, SOCKET)
}

/// Serves `listener` for as long as the process runs.
pub async fn serve(listener: std::os::unix::net::UnixListener, control: Arc<dyn Control>) {
    let listener = match UnixListener::from_std(listener) {
        Ok(listener) => listener,
        Err(error) => {
            tracing::warn!(%error, "the control socket is off");
            return;
        }
    };
    let at_once = Arc::new(Semaphore::new(AT_ONCE));
    loop {
        let Ok((mut stream, _)) = listener.accept().await else {
            tracing::warn!("could not accept a control client");
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        // Another user hears nothing at all.
        if let Err(why) = peer::check(&stream, Expect::SameUser) {
            tracing::warn!(why, "closed a control connection");
            continue;
        }
        if let Err(why) = not_own_agent(&stream, &control.own_pids()) {
            let _ = refuse(&mut stream, ErrorCode::Forbidden, why).await;
            continue;
        }
        let Ok(permit) = at_once.clone().try_acquire_owned() else {
            let _ = refuse(
                &mut stream,
                ErrorCode::Unavailable,
                "Ovra is busy; try again.",
            )
            .await;
            continue;
        };
        let control = control.clone();
        tokio::spawn(async move {
            serve_client(stream, control.as_ref()).await;
            drop(permit);
        });
    }
}

/// Refuses a peer that runs under Ovra itself: an agent of Ovra driving
/// the Ovra it runs in (say, restarting it) would cut its own work off.
fn not_own_agent(stream: &UnixStream, own: &[i32]) -> Result<(), &'static str> {
    let pid = stream
        .peer_cred()
        .ok()
        .and_then(|c| c.pid())
        .ok_or("no peer process")?;
    if peer::descends_from(pid, own, peer::parent) {
        return Err("Ovra's own agents may not drive Ovra through its control socket.");
    }
    Ok(())
}

async fn refuse(stream: &mut UnixStream, code: ErrorCode, message: &str) -> std::io::Result<()> {
    let line = error(None, code, message);
    stream.write_all(format!("{line}\n").as_bytes()).await
}

/// Answers `stream`'s lines one after another until it ends, stays quiet
/// for [`QUIET_MAX`] or sends a line longer than [`LINE_MAX`].
async fn serve_client(stream: UnixStream, control: &dyn Control) {
    let (read, mut write) = stream.into_split();
    let mut read = BufReader::new(read);
    let mut line = Vec::new();
    // Blank lines do not count as speaking.
    let mut quiet_until = tokio::time::Instant::now() + QUIET_MAX;
    loop {
        line.clear();
        let limit = u64::try_from(LINE_MAX + 1).unwrap_or(u64::MAX);
        let got = tokio::time::timeout_at(
            quiet_until,
            (&mut read).take(limit).read_until(b'\n', &mut line),
        )
        .await;
        match got {
            Ok(Ok(0)) | Err(_) | Ok(Err(_)) => return,
            Ok(Ok(_)) => {}
        }
        if line.len() > LINE_MAX {
            let said = error(None, ErrorCode::BadRequest, "the request is too large");
            let _ = write.write_all(format!("{said}\n").as_bytes()).await;
            return;
        }
        let text = String::from_utf8_lossy(&line);
        if text.trim().is_empty() {
            continue;
        }
        // A core that does not answer frees the place too.
        let said = tokio::time::timeout(QUIET_MAX, answer(control, text.trim()))
            .await
            .unwrap_or_else(|_| {
                error(None, ErrorCode::Unavailable, "Ovra did not answer in time.")
            });
        quiet_until = tokio::time::Instant::now() + QUIET_MAX;
        if write
            .write_all(format!("{said}\n").as_bytes())
            .await
            .is_err()
        {
            return;
        }
    }
}

/// The answer frame to request `line`.
pub(crate) async fn answer(control: &dyn Control, line: &str) -> String {
    let Ok(Value::Object(frame)) = serde_json::from_str::<Value>(line) else {
        return error(None, ErrorCode::BadRequest, "not a JSON request");
    };
    let id = frame.get("id").and_then(Value::as_u64);
    let Some(method) = frame.get("method").and_then(Value::as_str) else {
        return error(id, ErrorCode::BadRequest, "no method");
    };
    // Only `method` and `params` are read: nothing else rides along.
    let mut asked = json!({ "method": method });
    if let Some(params) = frame.get("params") {
        asked["params"] = params.clone();
    }
    if method.starts_with("control.") {
        let action = match serde_json::from_value::<Action>(asked) {
            Ok(action) => action,
            Err(e) => return error(id, ErrorCode::BadRequest, &e.to_string()),
        };
        return match control.act(action).await {
            Ok(result) => json!({ "id": id, "result": result }).to_string(),
            Err(why) => error(id, ErrorCode::Conflict, &why),
        };
    }
    let request = match serde_json::from_value::<Request>(asked) {
        Ok(request) => request,
        Err(e) => return error(id, ErrorCode::BadRequest, &e.to_string()),
    };
    if !allowed(&request) {
        return error(
            id,
            ErrorCode::Forbidden,
            &format!("{method} is not allowed over the control socket"),
        );
    }
    // What goes to the core is the request as read, written again.
    let Ok(Value::Object(mut checked)) = serde_json::to_value(&request) else {
        return error(id, ErrorCode::Internal, "could not write the request");
    };
    checked.insert("id".to_owned(), json!(id.unwrap_or(0)));
    control.core(Value::Object(checked).to_string()).await
}

fn error(id: Option<u64>, code: ErrorCode, message: &str) -> String {
    json!({ "id": id, "error": ProtocolError::new(code, message) }).to_string()
}

#[cfg(test)]
mod tests;
