//! Each running session's netproxy (`docs/specs/security.md`): started
//! before the runtime, stopped when the session ends, and told when the
//! project's allowlist changes.

use crate::protocol::agents::SessionId;
use crate::protocol::netproxy::{AllowedHost, Allowlist};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{EventSink, NetReporter, NetStarted, ProfileNetwork, ProjectStore, Secrets};

use super::{Sessions, lock};

type Result<T> = std::result::Result<T, ProtocolError>;

impl Sessions {
    /// What every session may reach, whatever its project.
    pub(crate) fn net_base(&self) -> Allowlist {
        self.net.as_ref().map(|n| n.base()).unwrap_or_default()
    }

    /// Starts the proxy of run `run` of `session` with `project`'s
    /// allowlist and returns the network for its profile: open without a
    /// netproxy. `conflict` if the session ended or started another run
    /// meanwhile; that run's proxy is left alone.
    pub(crate) async fn net_start(
        &self,
        projects: &dyn ProjectStore,
        secrets: &dyn Secrets,
        project: &ProjectId,
        session: &SessionId,
        run: u64,
        sink: EventSink,
    ) -> Result<ProfileNetwork> {
        let Some(net) = &self.net else {
            return Ok(ProfileNetwork::Open);
        };
        let allow = projects.allowlist(project)?;
        let core = lock(&self.ide).as_ref().map(|link| link.core.clone());
        let mut reporter = NetReporter::new(project.clone(), session.clone(), sink.clone())
            .with_core(crate::net::link(core.clone()));
        // Without a core nobody can be asked: no key is added.
        if let Some(core) = core {
            let consent = super::keys::consent(core, project.clone(), session.clone(), sink);
            reporter = reporter.with_key_consent(consent);
        }
        // The bindings, never values: the proxy reads a value when it
        // adds it.
        let bound = secrets.list(project)?;
        let variables = bound
            .iter()
            .filter_map(|s| Some((s.variable.clone()?, s.placeholder())))
            .collect();
        // It reaches its own provider's hosts, no other's (ADR 0011).
        let agent = self.find(session, |s| s.info().agent)?;
        let started = net
            .start(session.clone(), Some(agent), allow.clone(), reporter, bound)
            .await?;
        // The allowlist may have changed while the proxy started, and the
        // session may have ended: a running session gets the stored list,
        // an ended one loses its proxy.
        let _held = lock(&self.allowlists);
        let now = projects.allowlist(project);
        let current = self.find(session, |s| {
            let ours = s.run() == run;
            let current = ours && !s.info().status.is_ended();
            // A later run's proxy is left alone: ending this run already
            // stopped this one's.
            if ours && !current {
                net.stop(session);
            } else if current
                && let Ok(now) = &now
                && *now != allow
            {
                net.update(session, now.clone());
            }
            current
        })?;
        if !current {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                "the session ended while its netproxy started",
            ));
        }
        now?;
        Ok(ProfileNetwork::Proxy {
            address: started.address,
            ca_bundle: started.ca_bundle,
            variables,
        })
    }

    /// A proxy for one run that is no session (the Coordinator's answer,
    /// `docs/specs/coordinator-answers.md`): Claude's own hosts and nothing
    /// else, no project allowlist and no keys. Stopped when the guard drops.
    pub(crate) async fn net_once(
        &self,
        project: &ProjectId,
        id: &SessionId,
        sink: EventSink,
    ) -> Result<(ProfileNetwork, NetOnce)> {
        let Some(net) = &self.net else {
            return Ok((ProfileNetwork::Open, NetOnce(None)));
        };
        // Refusals are audited like a session's; nobody is asked for keys.
        let core = lock(&self.ide).as_ref().map(|link| link.core.clone());
        let reporter =
            NetReporter::new(project.clone(), id.clone(), sink).with_core(crate::net::link(core));
        let started = net
            .start(
                id.clone(),
                Some(crate::protocol::agents::AgentKind::Claude),
                Allowlist::default(),
                reporter,
                Vec::new(),
            )
            .await?;
        let network = ProfileNetwork::Proxy {
            address: started.address,
            ca_bundle: started.ca_bundle,
            variables: Vec::new(),
        };
        Ok((network, NetOnce(Some((net.clone(), id.clone())))))
    }

    /// A proxy for an account's sign-in (`docs/specs/sandbox-sign-in.md`):
    /// Claude's own hosts, which its login needs, and nothing else. It
    /// belongs to no project, so refusals are not written to an audit log.
    /// Stopped when the guard drops.
    pub(crate) async fn net_sign_in(
        &self,
        id: &SessionId,
        sink: EventSink,
    ) -> Result<(ProfileNetwork, NetOnce)> {
        let Some(net) = &self.net else {
            return Ok((ProfileNetwork::Open, NetOnce(None)));
        };
        let reporter = NetReporter::new(ProjectId(String::new()), id.clone(), sink);
        let started = net
            .start(
                id.clone(),
                Some(crate::protocol::agents::AgentKind::Claude),
                Allowlist::default(),
                reporter,
                Vec::new(),
            )
            .await?;
        let network = ProfileNetwork::Proxy {
            address: started.address,
            ca_bundle: started.ca_bundle,
            variables: Vec::new(),
        };
        Ok((network, NetOnce(Some((net.clone(), id.clone())))))
    }

    /// The door of `session`'s proxy for its agent browser, or `None` where
    /// sessions' network is open.
    pub(crate) async fn net_browser(&self, session: &SessionId) -> Result<Option<NetStarted>> {
        match &self.net {
            Some(net) => net.browser(session).await.map(Some),
            None => Ok(None),
        }
    }

    /// Lets `session`'s agent browser alone reach `site`.
    pub(crate) fn net_allow_browser(&self, session: &SessionId, site: AllowedHost) {
        if let Some(net) = &self.net {
            net.allow_browser(session, site);
        }
    }

    /// Called under the sessions' lock when a session ends.
    pub(crate) fn net_stop(&self, session: &SessionId) {
        if let Some(net) = &self.net {
            net.stop(session);
        }
    }

    /// Stores the project's allowlist and passes it to its running
    /// sessions' proxies, as one step against other changes.
    pub(crate) fn set_allowlist(
        &self,
        projects: &dyn ProjectStore,
        project: &ProjectId,
        allowlist: &Allowlist,
    ) -> Result<()> {
        let _held = lock(&self.allowlists);
        projects.set_allowlist(project, allowlist)?;
        if let Some(net) = &self.net {
            for session in self.running(project) {
                net.update(&session, allowlist.clone());
            }
        }
        Ok(())
    }
}

/// Stops a [`Sessions::net_once`] proxy when dropped.
pub(crate) struct NetOnce(Option<(std::sync::Arc<dyn crate::services::NetProxy>, SessionId)>);

impl Drop for NetOnce {
    fn drop(&mut self) {
        if let Some((net, id)) = &self.0 {
            net.stop(id);
        }
    }
}
