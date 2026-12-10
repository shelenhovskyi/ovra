//! The per-session network proxy and its reporter.

use super::*;
use crate::protocol::agents::{AgentKind, SessionId};
use crate::protocol::audit::AuditEvent;
use crate::protocol::netproxy::{AllowedHost, Allowlist, NetproxyEvent};
use crate::protocol::projects::ProjectId;
use crate::protocol::secrets::SecretInfo;
use crate::protocol::servers::ServerId;
use crate::protocol::{ErrorCode, ProtocolError};
use std::fmt::Debug;
use std::path::PathBuf;
use std::sync::Arc;

/// Per-session HTTP proxies that are a sandbox's only way out
/// (`docs/specs/security.md`; implemented by `ovra-netproxy`). Each allows
/// [`NetProxy::base`] plus the project's allowlist and refuses everything
/// else, loopback and private addresses whatever the name.
pub trait NetProxy: Send + Sync + Debug {
    /// What sessions may reach whatever their project: the hosts each
    /// provider's agent itself needs, every provider's together.
    fn base(&self) -> Allowlist;
    /// Starts the proxy of `session`, which allows `allow` and the hosts
    /// `agent`'s provider itself needs (ADR 0011) until
    /// [`NetProxy::stop`]; a server pod's (`agent` is `None`) allows
    /// `base()`. It adds each of `secrets` (the project's, fixed for this
    /// run) to requests for its host (`docs/specs/secrets.md`). Returns
    /// what [`ProfileNetwork::Proxy`] needs.
    fn start(
        &self,
        session: SessionId,
        agent: Option<AgentKind>,
        allow: Allowlist,
        refusals: NetReporter,
        secrets: Vec<SecretInfo>,
    ) -> BoxFuture<'_, Result<NetStarted>>;
    /// Starts the proxy of an extension's background run (`session` names
    /// it): CONNECT only, port 443 only, exactly `hosts` (DNS names) and
    /// nothing of any base list, each checked against the addresses it
    /// resolves to as every proxy's are. It adds no secrets. A proxy that
    /// cannot answers `unavailable`.
    fn start_hosts(
        &self,
        session: SessionId,
        hosts: Vec<String>,
        refusals: NetReporter,
    ) -> BoxFuture<'_, Result<NetStarted>> {
        let _ = (session, hosts, refusals);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this netproxy cannot limit an extension",
            ))
        })
    }
    /// One GET for an extension's Python tool
    /// (`docs/specs/ext-python-tools.md`): `url` must be `https://` on
    /// port 443 to exactly one of `hosts`, checked against the addresses
    /// it resolves to as every proxy's are, through the person's own
    /// proxy where they set one. No cookies, credentials or secrets of
    /// the person's; a redirect is answered, not followed; the body is
    /// cut to `max` bytes. A netproxy that cannot
    /// answers `unavailable`.
    fn fetch(&self, hosts: Vec<String>, url: String, max: usize) -> BoxFuture<'_, Result<Fetched>> {
        let _ = (hosts, url, max);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this netproxy cannot fetch for an extension",
            ))
        })
    }
    /// The door of `session`'s running proxy for its agent browser
    /// (`docs/specs/browser-in-sandbox.md`), opened on the first call: the
    /// same base, project list and loopback grants as the session's, kept
    /// in step, no secrets, and the sites the person allowed that browser
    /// alone ([`NetProxy::allow_browser`]). `not_found` for a session without
    /// a proxy; `unavailable` where a proxy cannot keep a browser apart.
    fn browser(&self, session: &SessionId) -> BoxFuture<'_, Result<NetStarted>> {
        let _ = session;
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this netproxy cannot keep a browser apart",
            ))
        })
    }
    /// Lets `session`'s browser door reach `site` too, and nothing else of
    /// the session's: the person allowed that site for this browser. Does
    /// nothing for a session without a proxy.
    fn allow_browser(&self, session: &SessionId, site: AllowedHost) {
        let _ = (session, site);
    }
    /// Replaces a running proxy's project allowlist; new connections follow
    /// it. Does nothing for a session without a proxy.
    fn update(&self, session: &SessionId, allow: Allowlist);
    /// Replaces the loopback grants of a running proxy: the managed
    /// servers it may reach as `localhost:<port>` (ADR 0008). An empty list
    /// revokes all. Does nothing for a session without a proxy.
    fn grant(&self, session: &SessionId, grants: Vec<LoopbackGrant>);
    /// Stops the proxy and its connections. Does nothing without one.
    fn stop(&self, session: &SessionId);
}

/// What [`NetProxy::fetch`] got back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetched {
    pub status: u16,
    pub body: Vec<u8>,
    /// The body was longer than asked for.
    pub cut: bool,
}

/// Opens a connection to one port in a server pod, never a host port.
pub type PodDial = Arc<dyn Fn() -> BoxFuture<'static, Result<PodConn>> + Send + Sync>;

/// One managed server a session's netproxy may reach (ADR 0008).
#[derive(Clone)]
pub struct LoopbackGrant {
    pub server: ServerId,
    pub port: u16,
    pub generation: u64,
    pub dial: PodDial,
}

impl Debug for LoopbackGrant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoopbackGrant")
            .field("server", &self.server)
            .field("port", &self.port)
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

/// A started netproxy: its address and, if it adds secrets, the CA
/// bundle for the sandbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetStarted {
    pub address: String,
    pub ca_bundle: Option<PathBuf>,
}

/// A request a netproxy saw end (`docs/specs/network-tab.md`). A tunnel
/// it does not look into has no method, path or status.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetRecord {
    pub method: Option<String>,
    pub host: String,
    pub port: u16,
    pub path: Option<String>,
    pub status: Option<u16>,
    pub sent: Option<u64>,
    pub received: Option<u64>,
    pub ms: Option<u64>,
    pub error: Option<String>,
}

/// What a [`NetReporter`] hands to the core, which implements it over a
/// weak handle: once the core is gone every call does nothing.
pub trait NetCore: Send + Sync + Debug {
    /// Writes `event` to the audit log.
    fn audit(&self, project: &ProjectId, session: &SessionId, event: AuditEvent);
    /// Keeps `record` for the task's Network tab.
    fn record(&self, project: &ProjectId, session: &SessionId, record: NetRecord);
    /// Tells the session's browser that `host` was refused.
    fn browser_refused(&self, session: &SessionId, host: &str, reason: &str);
}

/// How a netproxy reports one session's refusals to the core. Cheap to clone.
#[derive(Debug, Clone)]
pub struct NetReporter {
    project: ProjectId,
    session: SessionId,
    sink: EventSink,
    /// Where refusals are written to the audit log; `None` in tests of
    /// other crates.
    core: Option<Arc<dyn NetCore>>,
    /// Shared by the clones of one session's reporter.
    limit: Arc<std::sync::Mutex<RefusalWindow>>,
    /// Whether the person lets the session use a key; `None` refuses.
    consent: Option<KeyConsent>,
    /// Where passed requests go besides the core: tests of netproxies.
    #[cfg(feature = "fakes")]
    watch: Option<PassedWatch>,
}

#[cfg(feature = "fakes")]
#[derive(Clone)]
struct PassedWatch(Arc<dyn Fn(&NetRecord) + Send + Sync>);

#[cfg(feature = "fakes")]
impl Debug for PassedWatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PassedWatch")
    }
}

/// Asks whether a session may use a key, by the project's `UseKey` rules
/// or the person (`docs/specs/secrets-consent.md`). `true`: add it.
#[derive(Clone)]
pub struct KeyConsent(Arc<AskKey>);

type AskKey = dyn Fn(&SecretInfo) -> BoxFuture<'static, bool> + Send + Sync;

impl KeyConsent {
    pub fn new(
        ask: impl Fn(&SecretInfo) -> BoxFuture<'static, bool> + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(ask))
    }
}

impl Debug for KeyConsent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("KeyConsent")
    }
}

/// Refusals recorded in the current minute, and those left out.
#[derive(Debug)]
struct RefusalWindow {
    started: std::time::Instant,
    recorded: u32,
    left_out: u32,
}

/// Refusals one session records per minute; an agent in a loop must not
/// fill the audit log or flood the UI.
const MAX_REFUSALS_PER_MINUTE: u32 = 30;

/// Hosts and reasons are cut to this many characters.
const MAX_REFUSAL_TEXT: usize = 255;

impl NetReporter {
    pub fn new(project: ProjectId, session: SessionId, sink: EventSink) -> Self {
        Self {
            project,
            session,
            sink,
            core: None,
            limit: Arc::new(std::sync::Mutex::new(RefusalWindow {
                started: std::time::Instant::now(),
                recorded: 0,
                left_out: 0,
            })),
            consent: None,
            #[cfg(feature = "fakes")]
            watch: None,
        }
    }

    /// Also hands each passed request to `watch`, for tests of netproxies
    /// that have no core behind the reporter.
    #[cfg(feature = "fakes")]
    pub fn watch_passed(mut self, watch: impl Fn(&NetRecord) + Send + Sync + 'static) -> Self {
        self.watch = Some(PassedWatch(Arc::new(watch)));
        self
    }

    /// Who decides whether the session may use a key.
    pub fn with_key_consent(mut self, consent: KeyConsent) -> Self {
        self.consent = Some(consent);
        self
    }

    /// Whether the proxy may add `secret` to a request now. Waits while
    /// the person is asked; without a [`KeyConsent`] it refuses.
    pub fn key_consent(&self, secret: &SecretInfo) -> BoxFuture<'static, bool> {
        match &self.consent {
            Some(consent) => (consent.0)(secret),
            None => Box::pin(std::future::ready(false)),
        }
    }

    /// The session's project, whose secrets the proxy adds.
    pub fn project(&self) -> &ProjectId {
        &self.project
    }

    /// The proxy added secret `name` to a request for `host`: written to
    /// the audit log as `SecretUsed`, never with the value.
    pub fn secret_used(&self, name: &str, host: &str) {
        if let Some(core) = &self.core {
            core.audit(
                &self.project,
                &self.session,
                AuditEvent::SecretUsed {
                    name: name.to_owned(),
                    host: host.to_owned(),
                },
            );
        }
    }

    /// Reports to `core` too: the audit log, the Network tab, the browser.
    pub fn with_core(mut self, core: Option<Arc<dyn NetCore>>) -> Self {
        self.core = core;
        self
    }

    /// The proxy let a request through and it ended: kept for the task's
    /// Network tab, in memory only.
    pub fn passed(&self, record: NetRecord) {
        #[cfg(feature = "fakes")]
        if let Some(watch) = &self.watch {
            (watch.0)(&record);
        }
        if let Some(core) = &self.core {
            core.record(&self.project, &self.session, record);
        }
    }

    /// The proxy refused a connection to `host` (`host:port`): written to
    /// the audit log as `NetworkRefused` and shown to every front end, at
    /// most 30 a minute for one session. The first refusal after a full
    /// minute says how many were left out.
    pub fn refused(&self, host: &str, reason: &str) {
        // Every refusal is a row of the Network tab, whose ring bounds
        // them; only the audit log and the events are limited.
        if let Some(core) = &self.core {
            let (name, port) = match host.rsplit_once(':') {
                Some((name, port)) => (name, port.parse().unwrap_or(0)),
                None => (host, 0),
            };
            let row = NetRecord {
                host: name.to_owned(),
                port,
                error: Some(reason.chars().take(MAX_REFUSAL_TEXT).collect()),
                ..NetRecord::default()
            };
            core.record(&self.project, &self.session, row);
        }
        let left_out = {
            let mut window = self
                .limit
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut left_out = None;
            if window.started.elapsed() >= std::time::Duration::from_secs(60) {
                left_out = Some(window.left_out).filter(|n| *n > 0);
                *window = RefusalWindow {
                    started: std::time::Instant::now(),
                    recorded: 0,
                    left_out: 0,
                };
            }
            if window.recorded >= MAX_REFUSALS_PER_MINUTE {
                window.left_out += 1;
                return;
            }
            window.recorded += 1;
            left_out
        };
        if let Some(n) = left_out {
            self.record(
                "(more)",
                &format!("{n} more refusals in the last minute were left out"),
            );
        }
        self.record(host, reason);
    }

    fn record(&self, host: &str, reason: &str) {
        let cut = |text: &str| text.chars().take(MAX_REFUSAL_TEXT).collect::<String>();
        let (host, reason) = (cut(host), cut(reason));
        let (host, reason) = (host.as_str(), reason.as_str());
        if let Some(core) = &self.core {
            core.browser_refused(&self.session, host, reason);
            core.audit(
                &self.project,
                &self.session,
                AuditEvent::NetworkRefused {
                    host: host.to_owned(),
                    reason: reason.to_owned(),
                },
            );
        }
        self.sink.emit(NetproxyEvent::Refused {
            project: self.project.clone(),
            session: self.session.clone(),
            host: host.to_owned(),
            reason: reason.to_owned(),
        });
    }
}
