//! The per-session network proxy and its reporter.

#[allow(clippy::wildcard_imports)]
use super::*;
use crate::protocol::agents::SessionId;
use crate::protocol::netproxy::{AllowedHost, Allowlist};
use crate::protocol::secrets::SecretInfo;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{BoxFuture, LoopbackGrant, NetProxy, NetReporter, NetStarted, Result};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

/// A netproxy that proxies nothing: it records what each session's proxy
/// allows, hands out `fake-proxy:<session>` addresses, keeps each session's
/// reporter for tests to refuse through, and fails to start when `fails`
/// or when the session's proxy already runs.
#[derive(Debug, Default)]
pub struct FakeNetProxy {
    pub base: Vec<AllowedHost>,
    pub fails: bool,
    /// Running proxies: what each allows besides `base`, its reporter and
    /// the secrets it adds.
    pub running: Mutex<BTreeMap<SessionId, FakeProxyRun>>,
    /// Each running proxy's loopback grants: port and generation. Grants
    /// for a session without a running proxy are ignored.
    pub grants: Mutex<BTreeMap<SessionId, Vec<(u16, u64)>>>,
    /// Every start: the session, the agent it was started for, and how
    /// many hosts and secrets it was given besides `base`.
    pub starts: Mutex<Vec<ProxyStart>>,
    /// The browser doors opened, by session, with the sites each alone
    /// may reach; a door goes when its session's proxy stops.
    pub browsers: Mutex<BTreeMap<SessionId, Vec<AllowedHost>>>,
    /// Every fetch: the hosts it might reach and its URL.
    pub fetches: Mutex<Vec<(Vec<String>, String)>>,
}

/// One proxy start: the session, its agent, and how many hosts and secrets
/// it was given besides `base`.
pub type ProxyStart = (
    SessionId,
    Option<crate::protocol::agents::AgentKind>,
    usize,
    usize,
);

/// One fake proxy: its allowlist, reporter and secret bindings.
pub type FakeProxyRun = (Allowlist, NetReporter, Vec<SecretInfo>);

impl NetProxy for FakeNetProxy {
    fn base(&self) -> Allowlist {
        Allowlist {
            hosts: self.base.clone(),
        }
    }

    fn start(
        &self,
        session: SessionId,
        agent: Option<crate::protocol::agents::AgentKind>,
        allow: Allowlist,
        refusals: NetReporter,
        secrets: Vec<SecretInfo>,
    ) -> BoxFuture<'_, Result<NetStarted>> {
        lock(&self.starts).push((session.clone(), agent, allow.hosts.len(), secrets.len()));
        Box::pin(async move {
            if self.fails {
                return Err(ProtocolError::new(
                    ErrorCode::Unavailable,
                    "the fake netproxy fails",
                ));
            }
            let address = format!("fake-proxy:{}", session.0);
            let mut running = lock(&self.running);
            if running.contains_key(&session) {
                return Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    "the session's proxy already runs",
                ));
            }
            let ca_bundle = (!secrets.is_empty()).then(|| PathBuf::from("/fake-proxy/ca.pem"));
            running.insert(session, (allow, refusals, secrets));
            Ok(NetStarted { address, ca_bundle })
        })
    }

    /// Like `start`, without `base`: each host on 443 only.
    fn start_hosts(
        &self,
        session: SessionId,
        hosts: Vec<String>,
        refusals: NetReporter,
    ) -> BoxFuture<'_, Result<NetStarted>> {
        let allow = Allowlist {
            hosts: hosts
                .into_iter()
                .map(|host| AllowedHost {
                    host,
                    port: Some(443),
                })
                .collect(),
        };
        self.start(session, None, allow, refusals, Vec::new())
    }

    /// Answers `200` with `got <url>` for an `https://` URL to one of
    /// `hosts`, refuses any other.
    fn fetch(
        &self,
        hosts: Vec<String>,
        url: String,
        max: usize,
    ) -> BoxFuture<'_, Result<crate::services::Fetched>> {
        lock(&self.fetches).push((hosts.clone(), url.clone()));
        Box::pin(async move {
            let host = url
                .strip_prefix("https://")
                .and_then(|rest| rest.split('/').next())
                .unwrap_or("");
            if !hosts.iter().any(|h| h == host) {
                return Err(ProtocolError::new(
                    ErrorCode::Forbidden,
                    format!("{url} is not on the tool's hosts"),
                ));
            }
            let mut body = format!("got {url}").into_bytes();
            let cut = body.len() > max;
            body.truncate(max);
            Ok(crate::services::Fetched {
                status: 200,
                body,
                cut,
            })
        })
    }

    fn update(&self, session: &SessionId, allow: Allowlist) {
        if let Some(running) = lock(&self.running).get_mut(session) {
            running.0 = allow;
        }
    }

    fn grant(&self, session: &SessionId, grants: Vec<LoopbackGrant>) {
        // Like the real one: a session without a running proxy has nothing
        // to grant to.
        if !lock(&self.running).contains_key(session) {
            return;
        }
        let ports = grants.iter().map(|g| (g.port, g.generation)).collect();
        lock(&self.grants).insert(session.clone(), ports);
    }

    /// `fake-browser:<session>`, for a session whose proxy runs.
    fn browser(&self, session: &SessionId) -> BoxFuture<'_, Result<NetStarted>> {
        let session = session.clone();
        Box::pin(async move {
            if !lock(&self.running).contains_key(&session) {
                return Err(ProtocolError::new(
                    ErrorCode::NotFound,
                    "the session has no netproxy",
                ));
            }
            lock(&self.browsers).entry(session.clone()).or_default();
            Ok(NetStarted {
                address: format!("fake-browser:{}", session.0),
                ca_bundle: None,
            })
        })
    }

    fn allow_browser(&self, session: &SessionId, site: AllowedHost) {
        if !lock(&self.running).contains_key(session) {
            return;
        }
        let mut browsers = lock(&self.browsers);
        let sites = browsers.entry(session.clone()).or_default();
        if !sites.contains(&site) {
            sites.push(site);
        }
    }

    fn stop(&self, session: &SessionId) {
        lock(&self.grants).remove(session);
        lock(&self.running).remove(session);
        lock(&self.browsers).remove(session);
    }
}
