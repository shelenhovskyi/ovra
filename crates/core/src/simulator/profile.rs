//! `simulator_profile` (item 12 of the agent tools list): Instruments
//! records the project's running app for a few seconds and the agent reads
//! a short summary. Function names and table cells are the app's: the IDE
//! tools hand them to agents as untrusted data.

use std::sync::PoisonError;

use crate::Core;
use crate::protocol::simulator::{DeviceId, SimProfile, SimProfileQuery};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::ToolCaller;

use super::agent_may;
use super::look::cut;

/// The most functions a time recording answers.
const MAX_HOT: usize = 15;
/// The most tables, and first rows of each, the other kinds answer.
const MAX_TABLES: usize = 8;
const MAX_ROWS: usize = 5;
/// A longer name or row is cut.
const MAX_NAME: usize = 200;
const MAX_ROW: usize = 300;

/// Marks `device` as being recorded until dropped.
struct Recording<'a> {
    core: &'a Core,
    device: DeviceId,
}

impl Drop for Recording<'_> {
    fn drop(&mut self) {
        self.core
            .simulator_state()
            .profiling
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.device);
    }
}

impl Core {
    /// `simulator_profile`: records the running app `query.bundle` on the
    /// project's simulator, one recording a device at a time.
    pub async fn simulator_profile(
        &self,
        caller: &ToolCaller,
        device: &DeviceId,
        query: &SimProfileQuery,
    ) -> Result<SimProfile, ProtocolError> {
        query.check()?;
        let found = agent_may(self, caller, true).await?;
        self.may_use(caller, &found, device).await?;
        let fresh = self
            .simulator_state()
            .profiling
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(device.clone());
        if !fresh {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                "Instruments is already recording this simulator: try again when it ends",
            ));
        }
        let _recording = Recording {
            core: self,
            device: device.clone(),
        };
        let mut profile = self.simulators().profile(device, query).await?;
        profile.hot.truncate(MAX_HOT);
        for hot in &mut profile.hot {
            cut(&mut hot.name, MAX_NAME);
            cut(&mut hot.binary, MAX_NAME);
        }
        profile.tables.truncate(MAX_TABLES);
        for table in &mut profile.tables {
            cut(&mut table.schema, MAX_NAME);
            table.first.truncate(MAX_ROWS);
            for row in &mut table.first {
                cut(row, MAX_ROW);
            }
        }
        Ok(profile)
    }
}
