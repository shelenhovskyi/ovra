//! Public links to the project's dev servers (`docs/specs/tunnels.md`):
//! what `tunnel_open` and `tunnel_close` do, who decides, and the
//! `tunnels.*` requests the Preview tab sends.
//!
//! Anyone with a link reaches the server, so a link opens only after the
//! person's yes: a card on each try until they press Always allow, which
//! saves the project rule `PublicLink` (the switch). Bypass opens without
//! asking, as it does everything.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::Core;
use crate::agents::{AgentHost, ToolRequest, now_ms};
use crate::policy::offer::Offer;
use crate::protocol::agents::{SessionId, SessionMode, ToolCall};
use crate::protocol::audit::AuditEvent;
use crate::protocol::permissions::Decision;
use crate::protocol::policy::{AccessLevel, PolicyAction, PolicyRule};
use crate::protocol::projects::ProjectId;
use crate::protocol::servers::{ServerInfo, ServerStatus};
use crate::protocol::tunnels::{
    TunnelId, TunnelInfo, TunnelsEvent, TunnelsRequest, TunnelsResponse,
};
use crate::protocol::{ErrorCode, OkResponse, ProtocolError, Response};
use crate::services::ToolCaller;

type Result<T> = std::result::Result<T, ProtocolError>;

/// The card's tool name, and the project rule that is the switch.
pub(crate) const PUBLIC_LINK: &str = "PublicLink";

/// The open links, oldest first.
#[derive(Debug, Default)]
pub(crate) struct State {
    inner: Mutex<Inner>,
    /// Held while a link's program starts, so two tries never open two
    /// links to one server. Never held while the person is asked.
    gate: tokio::sync::Mutex<()>,
}

#[derive(Debug, Default)]
struct Inner {
    next: u64,
    open: Vec<Open>,
    /// Links whose program stopped before they were recorded.
    ended: BTreeSet<TunnelId>,
}

#[derive(Debug, Clone)]
struct Open {
    info: TunnelInfo,
    generation: u64,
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

/// The same run of the same server, still ready.
fn same_run(now: Option<&ServerInfo>, then: &ServerInfo) -> bool {
    now.is_some_and(|now| {
        now.id == then.id
            && now.generation == then.generation
            && now.port == then.port
            && now.status == ServerStatus::Ready
    })
}

impl Core {
    /// `tunnel_open`: a public link to the caller's running server `name`.
    pub async fn tunnel_open(&self, caller: &ToolCaller, name: &str) -> Result<TunnelInfo> {
        // Before the server is read, so no change after it goes unseen.
        let changes = crate::servers::changes(self);
        let server = self.tunnel_server(caller, name).await?;
        self.tunnel_may_ask(caller)?;
        if let Some(open) = self.tunnel_of(&server) {
            return Ok(open);
        }
        self.tunnel_may_open(caller, &server).await?;
        let state = self.tunnel_state();
        let _gate = state.gate.lock().await;
        if let Some(open) = self.tunnel_of(&server) {
            return Ok(open);
        }
        let restarted = || {
            ProtocolError::new(
                ErrorCode::Conflict,
                format!("{name} stopped or restarted meanwhile: no link is open"),
            )
        };
        // The person may have answered long after the server changed.
        if !same_run(crate::servers::current(self, &server.id).as_ref(), &server) {
            return Err(restarted());
        }
        let id = {
            let mut inner = state.lock();
            inner.next += 1;
            TunnelId(inner.next.to_string())
        };
        let weak = self.downgrade();
        let ended_id = id.clone();
        let ended = Box::new(move || {
            if let Some(core) = weak.upgrade() {
                core.tunnel_ended(&ended_id);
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
        let recorded = {
            let mut inner = state.lock();
            let live = !inner.ended.remove(&id)
                && same_run(crate::servers::current(self, &server.id).as_ref(), &server);
            if live {
                inner.open.push(Open {
                    info: info.clone(),
                    generation: server.generation,
                });
            }
            live
        };
        if !recorded {
            self.tunnels().close(&id);
            return Err(restarted());
        }
        crate::audit::record(
            self,
            &caller.project,
            Some(&caller.session),
            AuditEvent::PublicLinkOpened {
                server: server.id.clone(),
                name: server.name.clone(),
                url: info.url.clone(),
                generation: server.generation,
            },
        );
        self.tunnel_watch(&id, changes);
        self.emit(TunnelsEvent::Changed {
            project: caller.project.clone(),
        });
        Ok(info)
    }

    /// `tunnel_close`: closes the link to the caller's server `name`,
    /// whichever session of the same work dir opened it.
    pub async fn tunnel_close(&self, caller: &ToolCaller, name: &str) -> Result<()> {
        let mine: Vec<_> = self
            .server_list(caller)
            .await?
            .servers
            .into_iter()
            .map(|s| s.id)
            .collect();
        let id = self
            .tunnel_state()
            .lock()
            .open
            .iter()
            .find(|o| {
                o.info.project == caller.project
                    && o.info.name == name
                    && mine.contains(&o.info.server)
            })
            .map(|o| o.info.id.clone())
            .ok_or_else(|| {
                ProtocolError::new(
                    ErrorCode::NotFound,
                    format!("no public link to {name} is open"),
                )
            })?;
        self.tunnel_end(&id, "agent");
        Ok(())
    }

    /// The open link to this run of `server`, if any.
    fn tunnel_of(&self, server: &ServerInfo) -> Option<TunnelInfo> {
        self.tunnel_state()
            .lock()
            .open
            .iter()
            .find(|o| o.info.server == server.id && o.generation == server.generation)
            .map(|o| o.info.clone())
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

    /// Research and planning sessions never open one; Bypass opens it; a
    /// `PublicLink` deny rule refuses, an ask rule asks, an allow rule (the
    /// switch) opens; otherwise the person is asked.
    async fn tunnel_may_open(&self, caller: &ToolCaller, server: &ServerInfo) -> Result<()> {
        self.tunnel_may_ask(caller)?;
        let host = AgentHost::new(
            caller.session.clone(),
            caller.project.clone(),
            self.sessions().clone(),
            self.sink(),
        );
        self.tunnel_decide(caller, server, &host).await
    }

    /// Research and planning sessions never open or reuse a link.
    fn tunnel_may_ask(&self, caller: &ToolCaller) -> Result<()> {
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
        Ok(())
    }

    async fn tunnel_decide(
        &self,
        caller: &ToolCaller,
        server: &ServerInfo,
        host: &AgentHost,
    ) -> Result<()> {
        let rules = self
            .project_store()
            .policy(&caller.project)
            .map(|p| p.rules)
            .unwrap_or_default();
        let has = |action| {
            rules
                .iter()
                .any(|r| r.tool == PUBLIC_LINK && r.action == action)
        };
        if has(PolicyAction::Deny) {
            return Err(forbidden(
                "the project's policy refuses public links (PublicLink): ask the person if one is needed",
            ));
        }
        // Bypass skips the card, never the person's own deny.
        if host.task_level(self) == Some(AccessLevel::Bypass)
            || (!has(PolicyAction::Ask) && has(PolicyAction::Auto))
        {
            return Ok(());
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

    /// Closes a link once its server is no longer the same ready run. Any
    /// status change of any server wakes it, and it reads the server as it
    /// is then, so a missed or stale event never keeps a link open.
    fn tunnel_watch(&self, id: &TunnelId, mut changes: tokio::sync::watch::Receiver<u64>) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let weak = self.downgrade();
        let id = id.clone();
        runtime.spawn(async move {
            loop {
                let Some(core) = weak.upgrade() else { return };
                let open = core
                    .tunnel_state()
                    .lock()
                    .open
                    .iter()
                    .find(|o| o.info.id == id)
                    .cloned();
                let Some(open) = open else { return };
                let now = crate::servers::current(&core, &open.info.server);
                let live = now.is_some_and(|now| {
                    now.generation == open.generation && now.status == ServerStatus::Ready
                });
                if !live {
                    core.tunnel_end(&id, "server");
                    return;
                }
                drop(core);
                if changes.changed().await.is_err() {
                    return;
                }
            }
        });
    }

    /// Closes a link and forgets it.
    fn tunnel_end(&self, id: &TunnelId, why: &str) {
        self.tunnels().close(id);
        self.tunnel_forget(id, why);
    }

    /// The link's program stopped by itself.
    fn tunnel_ended(&self, id: &TunnelId) {
        let known = {
            let mut inner = self.tunnel_state().lock();
            let known = inner.open.iter().any(|o| &o.info.id == id);
            if !known {
                // Not recorded yet: `tunnel_open` sees this and gives up.
                inner.ended.insert(id.clone());
            }
            known
        };
        if known {
            self.tunnel_forget(id, "program");
        }
    }

    fn tunnel_forget(&self, id: &TunnelId, why: &str) {
        let gone = {
            let mut inner = self.tunnel_state().lock();
            let at = inner.open.iter().position(|o| &o.info.id == id);
            at.map(|at| inner.open.remove(at).info)
        };
        if let Some(info) = gone {
            crate::audit::record(
                self,
                &info.project,
                Some(&info.session),
                AuditEvent::PublicLinkClosed {
                    server: info.server,
                    name: info.name,
                    url: info.url,
                    why: why.to_owned(),
                },
            );
            self.emit(TunnelsEvent::Changed {
                project: info.project,
            });
        }
    }

    fn tunnel_list(&self, project: &ProjectId) -> Vec<TunnelInfo> {
        self.tunnel_state()
            .lock()
            .open
            .iter()
            .filter(|o| &o.info.project == project)
            .map(|o| o.info.clone())
            .collect()
    }
}

/// A session ended: the links it opened close with it.
pub(crate) fn session_ended(core: &Core, session: &SessionId) {
    let ids: Vec<_> = core
        .tunnel_state()
        .lock()
        .open
        .iter()
        .filter(|o| &o.info.session == session)
        .map(|o| o.info.id.clone())
        .collect();
    for id in ids {
        core.tunnel_end(&id, "session");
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
            core.tunnel_end(&id, "person");
            Ok(Response::Ok(OkResponse::Ok))
        }
    }
}
