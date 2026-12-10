//! Tool servers' screens (MCP Apps, `docs/specs/mcp-apps.md`, ADR 0041):
//! the screens finished tool calls brought, served from a loopback origin
//! per session and server, and the calls they make of their server, which
//! the core checks before the person or a saved rule allows them.

mod csp;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};

use crate::Core;
use crate::protocol::agents::SessionId;
use crate::protocol::apps::{AppsEvent, AppsRequest, AppsResponse, Screen, ScreenData, ScreenId};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError, Response};
use crate::services::{ScreenPage, ScreenServer, ShownScreen};

type Result<T> = std::result::Result<T, ProtocolError>;

/// A result larger than this is not passed to its screen.
const MAX_RESULT: usize = 1024 * 1024;
/// The screen's HTML larger than this is not served.
pub(crate) const MAX_HTML: usize = 2 * 1024 * 1024;
/// A session keeps at most this many screens; older ones are forgotten.
const MAX_SCREENS: usize = 50;
/// All sessions together keep at most this many screens.
const MAX_ALL: usize = 500;
/// Calls of one session's server's screens at once, and in a minute.
const AT_ONCE: usize = 4;
const PER_MINUTE: usize = 30;

#[derive(Debug, Default)]
pub(crate) struct State {
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    next: u64,
    screens: Vec<Entry>,
    /// Calls by session and server: those running, and when the last
    /// minute's started.
    calls: HashMap<(SessionId, String), Calls>,
    /// Every origin served, kept until its session's servers stop, also
    /// when the caps pushed out all of its screens.
    origins: HashSet<(SessionId, String)>,
}

#[derive(Debug, Default)]
struct Calls {
    running: usize,
    started: Vec<tokio::time::Instant>,
}

#[derive(Debug)]
struct Entry {
    screen: Screen,
    project: ProjectId,
    data: ScreenData,
    /// Dropped when the session's servers stop.
    connection: Option<Arc<dyn ScreenServer>>,
}

impl State {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The key of a session's server's origin: one listener each.
fn origin(session: &SessionId, server: &str) -> String {
    format!("{}/{server}", session.0)
}

fn not_found() -> ProtocolError {
    ProtocolError::new(ErrorCode::NotFound, "no such screen")
}

fn refused(text: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::Forbidden, text)
}

/// Serves `shown`'s screen and tells the UI. `ask_first`: the session's
/// network is limited, so the page runs only after the person's press.
pub(crate) async fn shown(
    core: &Core,
    session: &SessionId,
    project: &ProjectId,
    shown: ShownScreen,
    ask_first: bool,
) -> Result<()> {
    if shown.html.len() > MAX_HTML {
        return Err(refused("the screen is too large"));
    }
    let (csp, hosts) = csp::build(&shown.meta);
    let page = ScreenPage {
        html: shown.html,
        csp,
    };
    let key = (session.clone(), shown.server.clone());
    // Known before the page server starts a listener, so that servers
    // stopping meanwhile close it too.
    core.apps().lock().origins.insert(key.clone());
    let served = core
        .app_pages()
        .serve(&origin(session, &shown.server), page)
        .await;
    if !core.apps().lock().origins.contains(&key) {
        // The session's servers stopped while the page was being served.
        core.app_pages().close(&origin(session, &shown.server));
        return Err(refused("the task's session ended"));
    }
    let url = served?;
    let fits =
        |value: &Value| serde_json::to_vec(value).map_or(usize::MAX, |b| b.len()) <= MAX_RESULT;
    let result = fits(&shown.result).then_some(shown.result);
    let input = if fits(&shown.input) {
        shown.input
    } else {
        json!({})
    };
    let screen = {
        let mut inner = core.apps().lock();
        inner.next += 1;
        let screen = Screen {
            id: ScreenId(inner.next.to_string()),
            session: session.clone(),
            tool_use_id: shown.tool_use_id,
            server: shown.server,
            tool: shown.tool,
            url,
            ask_first,
            hosts,
            closed: false,
        };
        let mine = inner
            .screens
            .iter()
            .filter(|e| e.screen.session == *session)
            .count();
        if mine >= MAX_SCREENS
            && let Some(oldest) = inner
                .screens
                .iter()
                .position(|e| e.screen.session == *session)
        {
            inner.screens.remove(oldest);
        }
        if inner.screens.len() >= MAX_ALL {
            inner.screens.remove(0);
        }
        inner.screens.push(Entry {
            screen: screen.clone(),
            project: project.clone(),
            data: ScreenData { input, result },
            connection: Some(shown.connection),
        });
        screen
    };
    core.emit(AppsEvent::Shown(screen));
    Ok(())
}

/// The session's servers stopped: its screens' pages are gone and their
/// calls fail.
pub(crate) fn closed(core: &Core, session: &SessionId) {
    let servers: Vec<String> = {
        let mut inner = core.apps().lock();
        for entry in inner
            .screens
            .iter_mut()
            .filter(|e| e.screen.session == *session)
        {
            entry.screen.closed = true;
            entry.connection = None;
        }
        inner.calls.retain(|(s, _), _| s != session);
        let servers = inner
            .origins
            .iter()
            .filter(|(s, _)| s == session)
            .map(|(_, server)| server.clone())
            .collect();
        inner.origins.retain(|(s, _)| s != session);
        servers
    };
    if servers.is_empty() {
        return;
    }
    for server in servers {
        core.app_pages().close(&origin(session, &server));
    }
    core.emit(AppsEvent::Closed {
        session: session.clone(),
    });
}

pub(crate) async fn handle(core: &Core, request: AppsRequest) -> Result<Response> {
    match request {
        AppsRequest::List { session } => {
            let inner = core.apps().lock();
            let screens = inner
                .screens
                .iter()
                .filter(|e| e.screen.session == session)
                .map(|e| e.screen.clone())
                .collect();
            Ok(Response::Apps(AppsResponse::List(screens)))
        }
        AppsRequest::Data { session, screen } => {
            let inner = core.apps().lock();
            let entry = find(&inner, &session, &screen)?;
            Ok(Response::Apps(AppsResponse::Data(entry.data.clone())))
        }
        AppsRequest::Call {
            session,
            screen,
            method,
            params,
        } => {
            let result = call(core, &session, &screen, &method, &params).await?;
            Ok(Response::Apps(AppsResponse::Called(result)))
        }
    }
}

fn find<'a>(inner: &'a Inner, session: &SessionId, screen: &ScreenId) -> Result<&'a Entry> {
    inner
        .screens
        .iter()
        .find(|e| e.screen.id == *screen && e.screen.session == *session)
        .ok_or_else(not_found)
}

/// A screen's call of its own server, rebuilt from what may pass, checked,
/// and decided as the spec says before it runs.
async fn call(
    core: &Core,
    session: &SessionId,
    screen: &ScreenId,
    method: &str,
    params: &Value,
) -> Result<Value> {
    let (server, project, connection) = open(core, session, screen)?;
    // Every call counts, also one the person is asked about or refuses.
    let _slot = Slot::take(core, session, &server)?;
    let text = |field: &str| params.get(field).and_then(Value::as_str).map(str::to_owned);
    let (method, params) = match method {
        "tools/call" => {
            let name = text("name").ok_or_else(|| refused("a tool call names its tool"))?;
            if !connection.screen_may_call(&name) {
                return Err(refused(format!(
                    "{name} is not a tool this server's screens may call"
                )));
            }
            let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
            if !arguments.is_object() {
                return Err(refused("a tool call's arguments are an object"));
            }
            let tool = format!("{}{server}__{name}", crate::policy::MCP_PREFIX);
            let request = crate::agents::ToolRequest {
                name: tool,
                input: arguments.clone(),
                call: crate::protocol::agents::ToolCall::default(),
                written: None,
            };
            let title = format!("{server} screen wants to run {name}");
            let host = crate::agents::AgentHost::new(
                session.clone(),
                project,
                core.sessions().clone(),
                core.sink(),
            );
            let answer = host.ask_for_screen(request, &server, title).await;
            if answer.decision != crate::protocol::permissions::Decision::Allow {
                return Err(refused(answer.message.unwrap_or_else(|| {
                    "The person did not allow this call.".to_owned()
                })));
            }
            ("tools/call", json!({"name": name, "arguments": arguments}))
        }
        "resources/read" => {
            let uri = text("uri").ok_or_else(|| refused("a read names its resource"))?;
            if !uri.starts_with("ui://") {
                return Err(refused("a screen reads only its server's ui:// resources"));
            }
            ("resources/read", json!({"uri": uri}))
        }
        "ping" => return Ok(json!({})),
        other => return Err(refused(format!("a screen cannot send {other}"))),
    };
    // The session may have ended while the person was asked.
    let (_, _, connection) = open(core, session, screen)?;
    let answer = connection
        .call(method, params)
        .await
        .map_err(|why| ProtocolError::new(ErrorCode::Unavailable, why))?;
    if serde_json::to_vec(&answer).map_or(usize::MAX, |b| b.len()) > MAX_RESULT {
        return Err(refused("the server's answer is too large for its screen"));
    }
    Ok(answer)
}

/// The screen's server, project and connection, while its session runs.
fn open(
    core: &Core,
    session: &SessionId,
    screen: &ScreenId,
) -> Result<(String, ProjectId, Arc<dyn ScreenServer>)> {
    let inner = core.apps().lock();
    let entry = find(&inner, session, screen)?;
    match (&entry.connection, entry.screen.closed) {
        (Some(connection), false) => Ok((
            entry.screen.server.clone(),
            entry.project.clone(),
            connection.clone(),
        )),
        _ => Err(refused("This screen is closed: its task's session ended.")),
    }
}

/// One running call of a session's server's screens, counted while held.
struct Slot<'a> {
    core: &'a Core,
    key: (SessionId, String),
}

impl<'a> Slot<'a> {
    fn take(core: &'a Core, session: &SessionId, server: &str) -> Result<Self> {
        let key = (session.clone(), server.to_owned());
        let now = tokio::time::Instant::now();
        let mut inner = core.apps().lock();
        let calls = inner.calls.entry(key.clone()).or_default();
        calls
            .started
            .retain(|t| now.duration_since(*t) < Duration::from_secs(60));
        if calls.running >= AT_ONCE || calls.started.len() >= PER_MINUTE {
            return Err(refused("This screen makes too many calls; try again soon."));
        }
        calls.running += 1;
        calls.started.push(now);
        Ok(Self { core, key })
    }
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        if let Some(calls) = self.core.apps().lock().calls.get_mut(&self.key) {
            calls.running = calls.running.saturating_sub(1);
        }
    }
}
