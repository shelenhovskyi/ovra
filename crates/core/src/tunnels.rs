//! Public links to the project's dev servers (`docs/specs/tunnels.md`):
//! what `tunnel_open` and `tunnel_close` do, who decides, and the
//! `tunnels.*` requests the Preview tab sends.
//!
//! Anyone with a link reaches the server, so a link opens only after the
//! person's yes: a card on each try until they press Always allow, which
//! saves the project rule `PublicLink` (the switch). Bypass opens without
//! asking, as it does everything.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::Core;
use crate::agents::{AgentHost, ToolRequest, now_ms};
use crate::policy::offer::Offer;
use crate::protocol::agents::{SessionMode, ToolCall};
use crate::protocol::permissions::Decision;
use crate::protocol::policy::{AccessLevel, PolicyAction, PolicyRule};
use crate::protocol::projects::ProjectId;
use crate::protocol::servers::{ServerInfo, ServerStatus, ServersEvent};
use crate::protocol::tunnels::{
    TunnelId, TunnelInfo, TunnelsEvent, TunnelsRequest, TunnelsResponse,
};
use crate::protocol::{ErrorCode, Event, OkResponse, ProtocolError, Response};
use crate::services::ToolCaller;

type Result<T> = std::result::Result<T, ProtocolError>;

/// The card's tool name, and the project rule that is the switch.
pub(crate) const PUBLIC_LINK: &str = "PublicLink";

/// The open links, oldest first.
#[derive(Debug, Default)]
pub(crate) struct State {
    inner: Mutex<Inner>,
    /// One open at a time, so two tries never open two links.
    gate: tokio::sync::Mutex<()>,
}

#[derive(Debug, Default)]
struct Inner {
    next: u64,
    open: Vec<(TunnelInfo, u64)>,
}

impl State {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn forbidden(text: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::Forbidden, text)
}

/// The rule that is the switch: allowed for every link of the project.
fn switch_rule() -> PolicyRule {
    PolicyRule {
        tool: PUBLIC_LINK.to_owned(),
        pattern: None,
        action: PolicyAction::Auto,
        exact: false,
        from_approval: true,
        added_ms: None,
    }
}

impl Core {
    /// `tunnel_open`: a public link to the caller's running server `name`.
    pub async fn tunnel_open(&self, caller: &ToolCaller, name: &str) -> Result<TunnelInfo> {
        let server = self.tunnel_server(caller, name).await?;
        let state = self.tunnel_state();
        let _gate = state.gate.lock().await;
        if let Some((open, _)) = state
            .lock()
            .open
            .iter()
            .find(|(t, _)| t.server == server.id)
        {
            return Ok(open.clone());
        }
        self.tunnel_may_open(caller, &server).await?;
        let id = {
            let mut inner = state.lock();
            inner.next += 1;
            TunnelId(inner.next.to_string())
        };
        let weak = self.downgrade();
        let ended_id = id.clone();
        let ended = Box::new(move || {
            if let Some(core) = weak.upgrade() {
                core.tunnel_forget(&ended_id);
            }
        });
        let url = self.tunnels().open(&id, server.port, ended).await?;
        let info = TunnelInfo {
            id: id.clone(),
            project: caller.project.clone(),
            server: server.id.clone(),
            name: server.name.clone(),
            url,
            session: caller.session.clone(),
            opened_ms: now_ms(),
        };
        state.lock().open.push((info.clone(), server.generation));
        self.tunnel_watch(&info, server.generation);
        self.emit(TunnelsEvent::Changed {
            project: caller.project.clone(),
        });
        Ok(info)
    }

    /// `tunnel_close`: closes the caller's link to its server `name`.
    pub fn tunnel_close(&self, caller: &ToolCaller, name: &str) -> Result<()> {
        let id = self
            .tunnel_state()
            .lock()
            .open
            .iter()
            .find(|(t, _)| {
                t.project == caller.project && t.name == name && t.session == caller.session
            })
            .map(|(t, _)| t.id.clone())
            .ok_or_else(|| {
                ProtocolError::new(
                    ErrorCode::NotFound,
                    format!("no public link to {name} is open"),
                )
            })?;
        self.tunnel_end(&id);
        Ok(())
    }

    /// The caller's server `name`, running on this computer.
    async fn tunnel_server(&self, caller: &ToolCaller, name: &str) -> Result<ServerInfo> {
        let list = self.server_list(caller).await?;
        let server = list
            .servers
            .into_iter()
            .find(|s| {
                s.name == name
                    && !matches!(
                        s.status,
                        ServerStatus::Exited { .. } | ServerStatus::Failed { .. }
                    )
            })
            .ok_or_else(|| {
                ProtocolError::new(
                    ErrorCode::NotFound,
                    format!(
                        "{name} is not running in your work dir: start it with server_start first"
                    ),
                )
            })?;
        if server.host_url.is_none() {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                format!(
                    "{name} runs inside the sandbox; a public link needs a server on this computer"
                ),
            ));
        }
        if server.status != ServerStatus::Ready {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                format!("{name} is not ready yet"),
            ));
        }
        Ok(server)
    }

    /// Research and planning sessions never open one; Bypass and the
    /// project's switch open it; otherwise the person is asked.
    async fn tunnel_may_open(&self, caller: &ToolCaller, server: &ServerInfo) -> Result<()> {
        let (research, planning) = self.sessions().find(&caller.session, |s| {
            let info = s.info();
            (info.mode == SessionMode::Research, info.planning)
        })?;
        if research {
            return Err(forbidden("a research session opens no public links"));
        }
        if planning {
            return Err(forbidden(
                "Plan first: the person has not approved your plan yet, so Ovra opens no public link",
            ));
        }
        let host = AgentHost::new(
            caller.session.clone(),
            caller.project.clone(),
            self.sessions().clone(),
            self.sink(),
        );
        if host.task_level(self) == Some(AccessLevel::Bypass) {
            return Ok(());
        }
        let rules = self
            .project_store()
            .policy(&caller.project)
            .map(|p| p.rules)
            .unwrap_or_default();
        let rule = rules
            .iter()
            .find(|r| r.tool == PUBLIC_LINK && r.pattern.is_none());
        match rule.map(|r| r.action) {
            Some(PolicyAction::Auto) => return Ok(()),
            Some(PolicyAction::Deny) => {
                return Err(forbidden(
                    "the project's policy refuses public links (PublicLink): ask the person if one is needed",
                ));
            }
            Some(PolicyAction::Ask) | None => {}
        }
        let tool = ToolRequest {
            name: PUBLIC_LINK.to_owned(),
            input: serde_json::json!({"server": server.name, "port": server.port}),
            call: ToolCall::default(),
            written: None,
        };
        let title = format!("Open a public link to {}?", server.name);
        let reason = crate::protocol::permissions::PermissionReason {
            text: "Anyone with the link can reach this server until you stop it.".to_owned(),
            kind: None,
        };
        let always = |_: Option<&Path>, _: Option<&_>| Offer::from(Some(switch_rule()));
        let answer = host
            .ask_person(&tool, Some(title), Some(reason), always)
            .await;
        if answer.decision == Decision::Allow {
            Ok(())
        } else {
            Err(forbidden(format!(
                "the person did not open a public link to {}",
                server.name
            )))
        }
    }

    /// Closes a link when its server stops, ends or starts again.
    fn tunnel_watch(&self, info: &TunnelInfo, generation: u64) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let mut events = self.subscribe();
        let weak = self.downgrade();
        let (id, server) = (info.id.clone(), info.server.clone());
        runtime.spawn(async move {
            loop {
                let ended = match events.recv().await {
                    Ok(Event::Servers(ServersEvent::Status {
                        id: s,
                        status,
                        generation: g,
                        ..
                    })) if s == server => g != generation || !matches!(status, ServerStatus::Ready),
                    Ok(_) => false,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => false,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                };
                let Some(core) = weak.upgrade() else { return };
                let open = core
                    .tunnel_state()
                    .lock()
                    .open
                    .iter()
                    .any(|(t, _)| t.id == id);
                if !open {
                    return;
                }
                if ended {
                    core.tunnel_end(&id);
                    return;
                }
            }
        });
    }

    /// Closes a link and forgets it.
    fn tunnel_end(&self, id: &TunnelId) {
        self.tunnels().close(id);
        self.tunnel_forget(id);
    }

    /// Forgets a link whose program has stopped.
    fn tunnel_forget(&self, id: &TunnelId) {
        let gone = {
            let mut inner = self.tunnel_state().lock();
            let at = inner.open.iter().position(|(t, _)| &t.id == id);
            at.map(|at| inner.open.remove(at).0.project)
        };
        if let Some(project) = gone {
            self.emit(TunnelsEvent::Changed { project });
        }
    }

    fn tunnel_list(&self, project: &ProjectId) -> Vec<TunnelInfo> {
        self.tunnel_state()
            .lock()
            .open
            .iter()
            .filter(|(t, _)| &t.project == project)
            .map(|(t, _)| t.clone())
            .collect()
    }
}

pub(crate) fn handle(core: &Core, request: TunnelsRequest) -> Result<Response> {
    match request {
        TunnelsRequest::List { project } => Ok(Response::Tunnels(TunnelsResponse::List(
            core.tunnel_list(&project),
        ))),
        TunnelsRequest::Close { project, id } => {
            if !core.tunnel_list(&project).iter().any(|t| t.id == id) {
                return Err(ProtocolError::new(
                    ErrorCode::NotFound,
                    "no such public link",
                ));
            }
            core.tunnel_end(&id);
            Ok(Response::Ok(OkResponse::Ok))
        }
    }
}
