//! Copies of an app's data on a simulator (`docs/specs/ui-guards.md`):
//! made quietly before an agent's first launch of the app in its run, so
//! whatever its steps delete can be put back with one press, and before
//! each restore, so a restore is undone the same way. The service keeps
//! them in Ovra's data folder.

use std::path::PathBuf;

use crate::Core;
use crate::protocol::simulator::{DeviceId, SimSaved, bundle_id};
use crate::protocol::{ErrorCode, ProtocolError};

/// The folder in Ovra's data folder that holds them.
const DIR: &str = "simulator-data";

fn root(core: &Core) -> Result<PathBuf, ProtocolError> {
    core.data_dir()
        .map(|dir| dir.join(DIR))
        .ok_or_else(|| ProtocolError::new(ErrorCode::Unavailable, "Ovra has no data folder"))
}

fn checked_bundle(bundle: &str) -> Result<(), ProtocolError> {
    if bundle_id(bundle) {
        Ok(())
    } else {
        Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "a bundle id is letters, digits, dots and dashes, such as com.example.app",
        ))
    }
}

/// Copies the app `bundle`'s data on `device` now.
pub(super) async fn save(
    core: &Core,
    device: &DeviceId,
    bundle: &str,
    before_restore: bool,
) -> Result<(), ProtocolError> {
    checked_bundle(bundle)?;
    let root = root(core)?;
    core.simulators()
        .save_data(device, bundle, &root, before_restore)
        .await
        .map(drop)
}

/// `simulator.saved`: `device`'s copies, newest first.
pub(super) async fn list(core: &Core, device: &DeviceId) -> Result<SimSaved, ProtocolError> {
    let root = root(core)?;
    let copies = core.simulators().saved_data(device, &root).await?;
    Ok(SimSaved { copies })
}

/// `simulator.restore`: puts the copy `id` of `bundle`'s data back, after
/// copying what is there now.
pub(super) async fn restore(
    core: &Core,
    device: &DeviceId,
    bundle: &str,
    id: &str,
) -> Result<(), ProtocolError> {
    checked_bundle(bundle)?;
    let root = root(core)?;
    let copies = core.simulators().saved_data(device, &root).await?;
    if !copies.iter().any(|c| c.bundle == bundle && c.id == id) {
        return Err(ProtocolError::new(
            ErrorCode::NotFound,
            "that copy of the app's data is gone",
        ));
    }
    let acting = core.simulator_state().acting(device);
    let _acting = acting.lock().await;
    save(core, device, bundle, true).await?;
    core.simulators()
        .restore_data(device, bundle, &root, id)
        .await
}
