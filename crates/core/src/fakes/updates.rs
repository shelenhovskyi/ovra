use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::protocol::update::{Release, UpdateChannel};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{BoxFuture, Result, Updates};

use super::lock;

/// Updates the test hands out per channel with [`FakeUpdates::publish`];
/// "installing" only counts.
#[derive(Debug, Default)]
pub struct FakeUpdates {
    built: UpdateChannel,
    releases: Mutex<BTreeMap<&'static str, Release>>,
    failing: Mutex<Option<String>>,
    /// Channels looked at, in order.
    pub fetched: Mutex<Vec<UpdateChannel>>,
    /// How many times Restart to update installed.
    pub installed: AtomicUsize,
    /// Told on each install, for tests that wait for one.
    pub on_install: tokio::sync::Notify,
}

impl FakeUpdates {
    /// A build released on `channel`.
    pub fn built_on(channel: UpdateChannel) -> Self {
        Self {
            built: channel,
            ..Self::default()
        }
    }

    /// Makes `version` the newer build on `channel`.
    pub fn publish(&self, channel: UpdateChannel, version: &str, notes: &str) {
        lock(&self.releases).insert(
            channel.as_str(),
            Release {
                version: version.to_owned(),
                notes: notes.to_owned(),
            },
        );
    }

    /// Makes every look and install fail with `why`; `None` lets them
    /// through again.
    pub fn fail(&self, why: Option<&str>) {
        *lock(&self.failing) = why.map(str::to_owned);
    }
}

impl Updates for FakeUpdates {
    fn built_channel(&self) -> UpdateChannel {
        self.built
    }

    fn fetch(&self, channel: UpdateChannel) -> BoxFuture<'_, Result<Option<Release>>> {
        lock(&self.fetched).push(channel);
        let answer = match lock(&self.failing).clone() {
            Some(why) => Err(ProtocolError::new(ErrorCode::Unavailable, why)),
            None => Ok(lock(&self.releases).get(channel.as_str()).cloned()),
        };
        Box::pin(async move { answer })
    }

    fn install_and_restart(&self) -> Result<()> {
        if let Some(why) = lock(&self.failing).clone() {
            return Err(ProtocolError::new(ErrorCode::Internal, why));
        }
        self.installed.fetch_add(1, Ordering::Relaxed);
        self.on_install.notify_one();
        Ok(())
    }
}
