//! The phone companion, remote hosts and tunnels.

use super::*;
use crate::protocol::remote::{Device, Pairing, RemoteStatus};
use crate::protocol::ssh::{PreparedHost, RemoteHost};
use crate::protocol::tunnels::TunnelId;
use crate::ssh::{DaemonPath, Destination, HostId, MachineName};
use std::fmt::Debug;

/// Phone access over the LAN (ADR 0014; implemented by `ovra-remote`): a
/// listener on one private address that serves paired phones through
/// [`crate::Core::connect_phone`].
pub trait RemoteAccess: Send + Sync + Debug {
    fn status(&self) -> Result<RemoteStatus>;
    /// Starts listening on `address` (one of `RemoteStatus::addresses`;
    /// the first when `None`) and keeps it on across restarts. The service
    /// keeps `core` to serve phones until it is disabled.
    fn enable(&self, core: crate::Core, address: Option<String>) -> Result<RemoteStatus>;
    /// Stops listening and closes every phone's connection.
    fn disable(&self) -> Result<RemoteStatus>;
    /// Opens a pairing window for one phone; `Conflict` while off.
    fn start_pairing(&self) -> Result<Pairing>;
    /// The person's answer to a `remote.pairing_request`.
    fn answer_pairing(&self, id: &str, allow: bool) -> Result<()>;
    fn devices(&self) -> Result<Vec<Device>>;
    /// Forgets a phone and closes its connections.
    fn forget(&self, device: &str) -> Result<()>;
}

/// The remote machines this computer reaches over the person's own SSH
/// (ADR 0016; implemented by `ovra-ssh`). The core checks every value
/// before it gets here.
pub trait RemoteHosts: Send + Sync + Debug {
    fn list(&self) -> Result<Vec<RemoteHost>>;
    /// What `ssh -G` resolves for `destination` and the keys the person's
    /// own `known_hosts` has for it. Never accepts a key and never runs
    /// `ssh-keyscan`. Runs the person's tools, so it does not block.
    fn prepare<'a>(&'a self, destination: &'a Destination) -> BoxFuture<'a, Result<PreparedHost>>;
    /// Pins exactly `fingerprints`; `Conflict` when the person's
    /// `known_hosts` no longer has each of them for `destination`.
    fn add<'a>(
        &'a self,
        name: &'a MachineName,
        destination: &'a Destination,
        daemon: &'a DaemonPath,
        fingerprints: &'a [String],
    ) -> BoxFuture<'a, Result<RemoteHost>>;
    fn remove(&self, id: &HostId) -> Result<()>;
    fn rename(&self, id: &HostId, name: &MachineName) -> Result<RemoteHost>;
}

/// Public links to a port on this computer through the person's own
/// `cloudflared` or `ngrok` (implemented by `ovra-tunnel`;
/// `docs/specs/tunnels.md`). The core decides who may open one.
pub trait Tunnels: Send + Sync + Debug {
    /// Opens a link to `http://localhost:<port>` and answers its public
    /// `https://` URL. `ended` runs once if the link's program stops on its
    /// own later; not after [`Self::close`].
    fn open<'a>(
        &'a self,
        id: &'a TunnelId,
        port: u16,
        ended: Box<dyn FnOnce() + Send>,
    ) -> BoxFuture<'a, Result<String>>;
    /// Closes the link; an unknown id does nothing.
    fn close(&self, id: &TunnelId);
}

impl RemoteAccess for Unavailable {
    fn status(&self) -> Result<RemoteStatus> {
        self.err()
    }
    fn enable(&self, _: crate::Core, _: Option<String>) -> Result<RemoteStatus> {
        self.err()
    }
    fn disable(&self) -> Result<RemoteStatus> {
        self.err()
    }
    fn start_pairing(&self) -> Result<Pairing> {
        self.err()
    }
    fn answer_pairing(&self, _: &str, _: bool) -> Result<()> {
        self.err()
    }
    fn devices(&self) -> Result<Vec<Device>> {
        self.err()
    }
    fn forget(&self, _: &str) -> Result<()> {
        self.err()
    }
}

impl RemoteHosts for Unavailable {
    fn list(&self) -> Result<Vec<RemoteHost>> {
        self.err()
    }
    fn prepare<'a>(&'a self, _: &'a Destination) -> BoxFuture<'a, Result<PreparedHost>> {
        Box::pin(async move { self.err() })
    }
    fn add<'a>(
        &'a self,
        _: &'a MachineName,
        _: &'a Destination,
        _: &'a DaemonPath,
        _: &'a [String],
    ) -> BoxFuture<'a, Result<RemoteHost>> {
        Box::pin(async move { self.err() })
    }
    fn remove(&self, _: &HostId) -> Result<()> {
        self.err()
    }
    fn rename(&self, _: &HostId, _: &MachineName) -> Result<RemoteHost> {
        self.err()
    }
}

impl Tunnels for Unavailable {
    fn open<'a>(
        &'a self,
        _: &'a TunnelId,
        _: u16,
        _: Box<dyn FnOnce() + Send>,
    ) -> BoxFuture<'a, Result<String>> {
        self.later()
    }
    fn close(&self, _: &TunnelId) {}
}
