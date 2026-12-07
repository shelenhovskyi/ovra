use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::protocol::desktop::{DesktopAppId, DesktopKind};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{BoxFuture, DesktopAction, DesktopApps, Result};

use super::lock;

/// Launches nothing: keeps each app's command and working folder, answers a
/// snapshot naming the app, and records actions. [`FakeDesktopApps::end`]
/// ends one as if it quit.
#[derive(Default)]
pub struct FakeDesktopApps {
    pub fail: Mutex<Option<String>>,
    pub running: Mutex<BTreeMap<DesktopAppId, (Vec<String>, PathBuf)>>,
    pub actions: Mutex<Vec<(DesktopAppId, DesktopAction)>>,
    pub closed: Mutex<Vec<DesktopAppId>>,
    /// Each launch waits for this before it answers.
    pub hold: Mutex<Option<std::sync::Arc<tokio::sync::Notify>>>,
    ended: Mutex<BTreeMap<DesktopAppId, Box<dyn FnOnce() + Send>>>,
}

impl std::fmt::Debug for FakeDesktopApps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeDesktopApps")
            .field("running", &self.running)
            .finish_non_exhaustive()
    }
}

impl FakeDesktopApps {
    /// The app quits on its own.
    pub fn end(&self, id: &DesktopAppId) {
        lock(&self.running).remove(id);
        let ended = lock(&self.ended).remove(id);
        if let Some(ended) = ended {
            ended();
        }
    }

    fn known(&self, id: &DesktopAppId) -> Result<()> {
        if lock(&self.running).contains_key(id) {
            Ok(())
        } else {
            Err(ProtocolError::new(ErrorCode::NotFound, "the app ended"))
        }
    }
}

impl DesktopApps for FakeDesktopApps {
    fn ready(&self) -> Result<()> {
        Ok(())
    }

    fn launch<'a>(
        &'a self,
        id: &'a DesktopAppId,
        command: &'a [String],
        cwd: &'a Path,
        ended: Box<dyn FnOnce() + Send>,
    ) -> BoxFuture<'a, Result<DesktopKind>> {
        Box::pin(async move {
            if let Some(why) = lock(&self.fail).clone() {
                return Err(ProtocolError::new(ErrorCode::Unavailable, why));
            }
            lock(&self.running).insert(id.clone(), (command.to_vec(), cwd.to_path_buf()));
            lock(&self.ended).insert(id.clone(), ended);
            let hold = lock(&self.hold).clone();
            if let Some(hold) = hold {
                hold.notified().await;
            }
            Ok(DesktopKind::Web)
        })
    }

    fn snapshot<'a>(&'a self, id: &'a DesktopAppId) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            self.known(id)?;
            Ok(format!(
                "window \"App {}\"\n  button \"Save\" [ref=e1]",
                id.0
            ))
        })
    }

    fn act<'a>(&'a self, id: &'a DesktopAppId, action: DesktopAction) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.known(id)?;
            lock(&self.actions).push((id.clone(), action));
            Ok(())
        })
    }

    fn screenshot<'a>(&'a self, id: &'a DesktopAppId) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            self.known(id)?;
            Ok("iVBORw0KGgo=".to_owned())
        })
    }

    fn close(&self, id: &DesktopAppId) {
        lock(&self.running).remove(id);
        lock(&self.ended).remove(id);
        lock(&self.closed).push(id.clone());
    }
}
