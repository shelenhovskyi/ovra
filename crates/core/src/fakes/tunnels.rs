use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::protocol::tunnels::TunnelId;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{BoxFuture, Result, Tunnels};

use super::lock;

/// Opens `https://t<id>.example.test` for each link, or fails with `fail`.
/// Open links are kept with their port and their `ended` callback;
/// [`FakeTunnels::end`] ends one as if its program stopped.
#[derive(Default)]
pub struct FakeTunnels {
    pub fail: Mutex<Option<String>>,
    /// The program stops as soon as it gave its link.
    pub end_at_once: Mutex<bool>,
    pub open: Mutex<BTreeMap<TunnelId, u16>>,
    pub closed: Mutex<Vec<TunnelId>>,
    ended: Mutex<BTreeMap<TunnelId, Box<dyn FnOnce() + Send>>>,
}

impl std::fmt::Debug for FakeTunnels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeTunnels")
            .field("open", &self.open)
            .finish_non_exhaustive()
    }
}

impl FakeTunnels {
    /// The link's program stops on its own.
    pub fn end(&self, id: &TunnelId) {
        lock(&self.open).remove(id);
        let ended = lock(&self.ended).remove(id);
        if let Some(ended) = ended {
            ended();
        }
    }
}

impl Tunnels for FakeTunnels {
    fn open<'a>(
        &'a self,
        id: &'a TunnelId,
        port: u16,
        ended: Box<dyn FnOnce() + Send>,
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            if let Some(why) = lock(&self.fail).clone() {
                return Err(ProtocolError::new(ErrorCode::Unavailable, why));
            }
            if *lock(&self.end_at_once) {
                ended();
                return Ok(format!("https://t{}.example.test", id.0));
            }
            lock(&self.open).insert(id.clone(), port);
            lock(&self.ended).insert(id.clone(), ended);
            Ok(format!("https://t{}.example.test", id.0))
        })
    }

    fn close(&self, id: &TunnelId) {
        lock(&self.open).remove(id);
        lock(&self.ended).remove(id);
        lock(&self.closed).push(id.clone());
    }
}
