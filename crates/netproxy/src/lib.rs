//! Per-session HTTP proxies with a host allowlist: the only way out of an
//! agent sandbox (`docs/specs/security.md`).
//!
//! Each session gets its own proxy on a Unix socket (a 127.0.0.1 port on
//! Windows), which the platform's sandbox helper bridges to a local port
//! inside the sandbox. A proxy takes CONNECT (any TLS) and plain `http://`
//! requests, and lets through only hosts in the base list (what `claude`
//! needs) or the project's allowlist, on 443 and 80 unless an entry names
//! a port. It resolves names itself and refuses loopback, private and
//! link-local addresses whatever the name. Every refusal goes to the core.
//! An extension's background run gets a proxy of its own
//! (`NetProxy::start_hosts`): CONNECT to port 443 of exactly its hosts,
//! no base list and no secrets.
//! A session's agent browser gets a door of its own on the session's proxy
//! (`NetProxy::browser`): the same base, project list and grants, kept in
//! step, no secrets, plus the sites the person allowed that browser alone.
//! Without TLS inspection it cannot see inside a tunnel.
//!
//! Contract: `ovra_core::services::NetProxy`; fake:
//! `ovra_core::fakes::FakeNetProxy`.

mod base;
mod ca;
mod dial;
mod fetch;
mod inject;
mod rules;
mod serve;
mod tls;
mod upstream;
mod url;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock};

use ovra_core::protocol::agents::{AgentKind, SessionId};
use ovra_core::protocol::netproxy::{AllowedHost, Allowlist};
use ovra_core::protocol::projects::ProjectId;
use ovra_core::protocol::secrets::SecretInfo;
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{
    BoxFuture, LoopbackGrant, NetProxy, NetReporter, NetStarted, Result, Secrets,
};
use tokio::sync::Semaphore;
use tokio::task::{JoinHandle, JoinSet};

use crate::ca::SessionCa;
use crate::dial::Dial;
use crate::inject::Bound;
use crate::rules::{Rule, Rules};
use crate::serve::{SessionNet, Shared};
use crate::tls::Roots;
use crate::upstream::Upstream;

/// Connections all proxies serve at once, and one session's proxy; more
/// wait. Keeps agents from using up the daemon's file descriptors.
const MAX_CONNECTIONS: usize = 256;
const MAX_SESSION_CONNECTIONS: usize = 64;

/// The netproxies of every session.
#[derive(Debug)]
pub struct NetProxies {
    /// Each provider's base rules: what its sessions reach besides the
    /// project's list.
    bases: BTreeMap<AgentKind, Arc<[Rule]>>,
    /// Every provider's base rules together: what a server pod reaches,
    /// and the hosts no secret is ever added for.
    base: Arc<[Rule]>,
    shared: Arc<Shared>,
    /// A private folder for the sockets (Unix).
    dir: PathBuf,
    /// Connections all sessions' proxies serve at once.
    connections: Arc<Semaphore>,
    running: Mutex<BTreeMap<SessionId, Running>>,
    /// Where secrets' values are read when the proxy adds them.
    secrets: Arc<dyn Secrets>,
    /// The roots trusted upstream, read when a session first has secrets.
    roots: OnceLock<Roots>,
}

#[derive(Debug)]
struct Running {
    net: Arc<SessionNet>,
    /// The accept loop; it owns the connections, so aborting it ends them.
    task: JoinHandle<()>,
    /// The socket's own folder (Unix).
    socket: Option<PathBuf>,
    /// The session's agent browser's door, once opened.
    browser: Option<Door>,
    /// The sites the person allowed the session's browser alone.
    own: Vec<AllowedHost>,
}

impl Running {
    fn end(self) {
        if let Some(door) = self.browser {
            door.end();
        }
        self.task.abort();
        if let Some(folder) = self.socket {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

/// The door of a session's proxy for its agent browser: its own listener
/// and rules, whose project list is the session's plus `own`.
#[derive(Debug)]
struct Door {
    net: Arc<SessionNet>,
    task: JoinHandle<()>,
    socket: Option<PathBuf>,
    address: String,
}

impl Door {
    fn end(self) {
        self.task.abort();
        if let Some(folder) = self.socket {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    /// The session's project list and the browser's own sites, for its rules.
    fn set(&self, project: &[AllowedHost], own: &[AllowedHost]) {
        self.net
            .rules
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .project = with_own(project, own);
    }
}

/// `project` and the sites of `own` it does not list.
fn with_own(project: &[AllowedHost], own: &[AllowedHost]) -> Vec<AllowedHost> {
    let mut hosts = project.to_vec();
    hosts.extend(own.iter().filter(|h| !project.contains(h)).cloned());
    hosts
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn internal(message: String) -> ProtocolError {
    ProtocolError::new(ErrorCode::Internal, message)
}

impl NetProxies {
    /// Proxies for the environment Ovra runs in: its base list follows the
    /// user's Bedrock, Vertex, Foundry or gateway settings, and it chains
    /// to the user's own proxy. Sockets go in a new private folder under
    /// the system's temporary folder.
    /// `secrets` gives the values the proxies add
    /// (`docs/specs/secrets.md`).
    pub fn from_env(secrets: Arc<dyn Secrets>) -> Result<Self> {
        let var = |name: &str| std::env::var(name).ok();
        Self::new(&var, Arc::new(dial::Net), secrets)
    }

    fn new(
        var: &dyn Fn(&str) -> Option<String>,
        dial: Arc<dyn Dial>,
        secrets: Arc<dyn Secrets>,
    ) -> Result<Self> {
        let bases: BTreeMap<AgentKind, Arc<[Rule]>> = base::PROVIDERS
            .into_iter()
            .map(|agent| (agent, base::rules(agent, var).into()))
            .collect();
        let mut every: Vec<Rule> = Vec::new();
        for rule in bases.values().flat_map(|rules| rules.iter()) {
            if !every.contains(rule) {
                every.push(rule.clone());
            }
        }
        Ok(Self {
            bases,
            base: every.into(),
            shared: Arc::new(Shared {
                dial,
                upstream: Upstream::from_env(var),
            }),
            dir: private_dir()?,
            connections: Arc::new(Semaphore::new(MAX_CONNECTIONS)),
            running: Mutex::default(),
            secrets,
            roots: OnceLock::new(),
        })
    }

    /// The roots trusted upstream, read the first time they are needed.
    async fn roots(&self) -> Result<Roots> {
        if let Some(roots) = self.roots.get() {
            return Ok(roots.clone());
        }
        let read =
            tokio::task::spawn_blocking(|| Roots::from_env(&|name: &str| std::env::var(name).ok()))
                .await
                .map_err(|e| internal(format!("reading the system's roots: {e}")))?;
        Ok(self.roots.get_or_init(|| read).clone())
    }

    /// The base rules of a proxy for `agent`'s session: that provider's
    /// own; a server pod's (`None`) every provider's, as before providers.
    fn base_of(&self, agent: Option<AgentKind>) -> Arc<[Rule]> {
        match agent {
            Some(agent) => self.bases.get(&agent).cloned().unwrap_or_default(),
            None => self.base.clone(),
        }
    }

    /// What the session's proxy needs to add `secrets`, and the CA bundle
    /// it writes into `folder`; `None` if no secret is left to add.
    /// Secrets for any provider's own hosts (the base lists) are never
    /// added.
    async fn bind_secrets(
        &self,
        project: ProjectId,
        secrets: Vec<SecretInfo>,
        folder: &Path,
    ) -> Result<Option<(Bound, PathBuf)>> {
        let secrets: Vec<SecretInfo> = secrets
            .into_iter()
            // A simulator password is only typed, never sent.
            .filter(|s| {
                !s.simulator
                    && inject::binding(&s.host)
                        .is_some_and(|(host, _)| !self.base.iter().any(|r| r.host == host))
            })
            .collect();
        if secrets.is_empty() {
            return Ok(None);
        }
        let mut hosts: Vec<String> = secrets
            .iter()
            .filter_map(|s| inject::binding(&s.host).map(|(host, _)| host))
            .collect();
        hosts.sort();
        hosts.dedup();
        let roots = self.roots().await?;
        let ca = SessionCa::new(&hosts).map_err(|e| internal(format!("the session CA: {e}")))?;
        let path = folder.join("ca.pem");
        write_private(&path, roots.bundle(ca.pem()).as_bytes())
            .map_err(|e| internal(format!("writing {}: {e}", path.display())))?;
        let client = roots.client().map_err(internal)?;
        let bound = Bound {
            ca,
            secrets,
            project,
            store: self.secrets.clone(),
            client,
        };
        Ok(Some((bound, path)))
    }
}

/// A new file only this user can read.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// A new folder in `dir` only this user can open.
fn new_folder(dir: &Path) -> Result<PathBuf> {
    let folder = dir.join(random_name());
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(&folder)
        .map_err(|e| internal(format!("creating {}: {e}", folder.display())))?;
    Ok(folder)
}

/// A new folder only this user can open, with a short path: Unix socket
/// paths are limited to about 100 bytes.
fn private_dir() -> Result<PathBuf> {
    let tmp = socket_base(std::env::temp_dir());
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    for _ in 0..100u32 {
        let dir = tmp.join(format!("ovra-net-{}", random_name()));
        match builder.create(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(internal(format!("creating {}: {e}", dir.display()))),
        }
    }
    Err(internal("no free folder for the netproxy's sockets".into()))
}

/// The longest Unix socket path every Unix takes: macOS has 104 bytes for
/// it, the closing NUL included (Linux 108).
#[cfg(unix)]
const MAX_SOCKET_PATH: usize = 103;

/// What a session's socket path adds to the temporary folder:
/// `/ovra-net-<name>/<name>/p.sock`.
#[cfg(unix)]
const SOCKET_SUFFIX: usize = "/ovra-net-".len() + 16 + 1 + 16 + "/p.sock".len();

/// The folder for the sockets' folder: the temporary folder, or `/tmp` when
/// a socket path under the temporary folder would be too long to bind (a
/// deep `TMPDIR`, as some tools set). The folder is private either way.
fn socket_base(tmp: PathBuf) -> PathBuf {
    #[cfg(unix)]
    if tmp.as_os_str().len() + SOCKET_SUFFIX > MAX_SOCKET_PATH {
        return PathBuf::from("/tmp");
    }
    tmp
}

/// 64 random bits as hex: a folder name nobody can guess or take first.
fn random_name() -> String {
    format!("{:016x}", rand::random::<u64>())
}

impl Drop for NetProxies {
    fn drop(&mut self) {
        for (_, running) in std::mem::take(&mut *lock(&self.running)) {
            running.end();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl NetProxies {
    /// Serves `net` on `listener` as `session`'s proxy until it stops.
    fn serve(
        &self,
        session: SessionId,
        listener: Listener,
        net: Arc<SessionNet>,
        socket: Option<PathBuf>,
    ) -> Result<()> {
        let task = tokio::spawn(accept(
            listener,
            self.shared.clone(),
            net.clone(),
            self.connections.clone(),
        ));
        let running = Running {
            net,
            task,
            socket,
            browser: None,
            own: Vec::new(),
        };
        let mut all = lock(&self.running);
        if all.contains_key(&session) {
            drop(all);
            running.end();
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                format!("session {} already has a netproxy", session.0),
            ));
        }
        all.insert(session, running);
        Ok(())
    }
}

impl NetProxy for NetProxies {
    fn base(&self) -> Allowlist {
        rules::as_allowlist(&self.base)
    }

    fn start(
        &self,
        session: SessionId,
        agent: Option<AgentKind>,
        allow: Allowlist,
        refusals: NetReporter,
        secrets: Vec<SecretInfo>,
    ) -> BoxFuture<'_, Result<NetStarted>> {
        Box::pin(async move {
            if lock(&self.running).contains_key(&session) {
                return Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    format!("session {} already has a netproxy", session.0),
                ));
            }
            let (listener, address, mut socket) = bind(&self.dir).await?;
            let mut ca_bundle = None;
            let mut bound = None;
            if !secrets.is_empty() {
                let folder = match &socket {
                    Some(folder) => folder.clone(),
                    None => new_folder(&self.dir)?,
                };
                socket = Some(folder.clone());
                let made = self
                    .bind_secrets(refusals.project().clone(), secrets, &folder)
                    .await;
                match made {
                    Ok(Some((made, path))) => {
                        bound = Some(made);
                        ca_bundle = Some(path);
                    }
                    Ok(None) => {}
                    Err(e) => {
                        let _ = std::fs::remove_dir_all(folder);
                        return Err(e);
                    }
                }
            }
            let net = Arc::new(SessionNet {
                rules: RwLock::new(Rules {
                    base: self.base_of(agent),
                    project: allow.hosts,
                }),
                reporter: refusals,
                bound,
                grants: tokio::sync::watch::Sender::new(Arc::default()),
                tunnels_only: false,
            });
            self.serve(session, listener, net, socket)?;
            Ok(NetStarted { address, ca_bundle })
        })
    }

    fn start_hosts(
        &self,
        session: SessionId,
        hosts: Vec<String>,
        refusals: NetReporter,
    ) -> BoxFuture<'_, Result<NetStarted>> {
        Box::pin(async move {
            if lock(&self.running).contains_key(&session) {
                return Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    format!("session {} already has a netproxy", session.0),
                ));
            }
            let (listener, address, socket) = bind(&self.dir).await?;
            let net = Arc::new(SessionNet {
                rules: RwLock::new(Rules {
                    base: Arc::default(),
                    project: hosts
                        .into_iter()
                        .map(|host| AllowedHost {
                            host,
                            port: Some(443),
                        })
                        .collect(),
                }),
                reporter: refusals,
                bound: None,
                grants: tokio::sync::watch::Sender::new(Arc::default()),
                tunnels_only: true,
            });
            self.serve(session, listener, net, socket)?;
            Ok(NetStarted {
                address,
                ca_bundle: None,
            })
        })
    }

    fn fetch(
        &self,
        hosts: Vec<String>,
        url: String,
        max: usize,
    ) -> BoxFuture<'_, Result<ovra_core::services::Fetched>> {
        Box::pin(async move {
            let client = self.roots().await?.client().map_err(internal)?;
            fetch::fetch(&self.shared, client, hosts, &url, max).await
        })
    }

    fn update(&self, session: &SessionId, allow: Allowlist) {
        if let Some(running) = lock(&self.running).get(session) {
            if let Some(door) = &running.browser {
                door.set(&allow.hosts, &running.own);
            }
            running
                .net
                .rules
                .write()
                .unwrap_or_else(PoisonError::into_inner)
                .project = allow.hosts;
        }
    }

    fn grant(&self, session: &SessionId, grants: Vec<LoopbackGrant>) {
        if let Some(running) = lock(&self.running).get(session) {
            let grants = Arc::new(serve::grants(grants));
            if let Some(door) = &running.browser {
                door.net.grants.send_replace(grants.clone());
            }
            running.net.grants.send_replace(grants);
        }
    }

    fn browser(&self, session: &SessionId) -> BoxFuture<'_, Result<NetStarted>> {
        let session = session.clone();
        Box::pin(async move {
            let missing = || {
                ProtocolError::new(
                    ErrorCode::NotFound,
                    format!("session {} has no netproxy", session.0),
                )
            };
            let open = |running: &Running| {
                running.browser.as_ref().map(|door| NetStarted {
                    address: door.address.clone(),
                    ca_bundle: None,
                })
            };
            {
                let all = lock(&self.running);
                let running = all.get(&session).ok_or_else(missing)?;
                if let Some(started) = open(running) {
                    return Ok(started);
                }
            }
            let (listener, address, socket) = bind(&self.dir).await?;
            let mut all = lock(&self.running);
            let running = match all.get_mut(&session) {
                Some(running) if running.browser.is_none() => running,
                // Stopped meanwhile, or another call opened the door first.
                found => {
                    let started = found.and_then(|r| open(r));
                    drop(all);
                    if let Some(folder) = socket {
                        let _ = std::fs::remove_dir_all(folder);
                    }
                    return started.ok_or_else(missing);
                }
            };
            let mut rules = running
                .net
                .rules
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            rules.project = with_own(&rules.project, &running.own);
            let net = Arc::new(SessionNet {
                rules: RwLock::new(rules),
                reporter: running.net.reporter.clone(),
                // Never the session's secrets: a page could read what they add.
                bound: None,
                grants: tokio::sync::watch::Sender::new(running.net.grants.borrow().clone()),
                tunnels_only: running.net.tunnels_only,
            });
            let task = tokio::spawn(accept(
                listener,
                self.shared.clone(),
                net.clone(),
                self.connections.clone(),
            ));
            running.browser = Some(Door {
                net,
                task,
                socket,
                address: address.clone(),
            });
            Ok(NetStarted {
                address,
                ca_bundle: None,
            })
        })
    }

    fn allow_browser(&self, session: &SessionId, site: AllowedHost) {
        let mut all = lock(&self.running);
        let Some(running) = all.get_mut(session) else {
            return;
        };
        if running.own.contains(&site) {
            return;
        }
        running.own.push(site);
        if let Some(door) = &running.browser {
            let project = running
                .net
                .rules
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .project
                .clone();
            door.set(&project, &running.own);
        }
    }

    fn stop(&self, session: &SessionId) {
        let running = lock(&self.running).remove(session);
        if let Some(running) = running {
            running.end();
        }
    }
}

#[cfg(unix)]
type Listener = tokio::net::UnixListener;
#[cfg(not(unix))]
type Listener = tokio::net::TcpListener;

/// A Unix socket in its own new folder in `dir`, with a name nobody can
/// guess, so that a sandbox can open exactly one session's socket: the
/// address is its path.
#[cfg(unix)]
async fn bind(dir: &std::path::Path) -> Result<(Listener, String, Option<PathBuf>)> {
    let folder = dir.join(random_name());
    let mut builder = std::fs::DirBuilder::new();
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(&folder)
        .map_err(|e| internal(format!("creating {}: {e}", folder.display())))?;
    let path = folder.join("p.sock");
    let listener = Listener::bind(&path)
        .map_err(|e| internal(format!("netproxy socket {}: {e}", path.display())))?;
    Ok((listener, path.to_string_lossy().into_owned(), Some(folder)))
}

/// A 127.0.0.1 port: the address is `127.0.0.1:<port>`.
#[cfg(not(unix))]
async fn bind(_dir: &std::path::Path) -> Result<(Listener, String, Option<PathBuf>)> {
    let listener = Listener::bind(("127.0.0.1", 0))
        .await
        .map_err(|e| internal(format!("netproxy port: {e}")))?;
    let address = listener
        .local_addr()
        .map_err(|e| internal(format!("netproxy port: {e}")))?
        .to_string();
    Ok((listener, address, None))
}

async fn accept(
    listener: Listener,
    shared: Arc<Shared>,
    net: Arc<SessionNet>,
    all: Arc<Semaphore>,
) {
    let limit = Arc::new(Semaphore::new(MAX_SESSION_CONNECTIONS));
    let mut connections = JoinSet::new();
    loop {
        let (Ok(permit), Ok(global)) = (
            limit.clone().acquire_owned().await,
            all.clone().acquire_owned().await,
        ) else {
            return;
        };
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            Some(_) = connections.join_next(), if !connections.is_empty() => continue,
        };
        let Ok((stream, _)) = accepted else {
            // Out of file descriptors, say: let connections finish.
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            continue;
        };
        let (shared, net) = (shared.clone(), net.clone());
        connections.spawn(async move {
            serve::serve(stream, shared, net).await;
            drop((permit, global));
        });
    }
}

#[cfg(feature = "fuzzing")]
pub mod fuzzing;
#[cfg(test)]
mod props;
#[cfg(test)]
mod tests;
