//! What the computer does by itself (`ondevice.*`,
//! `docs/specs/on-device.md`): dictation into message boxes, and naming
//! tasks with its own small model before Claude is asked.

use crate::Core;
use crate::protocol::ondevice::{OnDeviceRequest, OnDeviceResponse, OnDeviceState};
use crate::protocol::{OkResponse, ProtocolError, Response};
use crate::services::{NameAsk, NamedTask};

pub(crate) async fn handle(
    core: &Core,
    request: OnDeviceRequest,
) -> Result<Response, ProtocolError> {
    match request {
        OnDeviceRequest::Get => {}
        OnDeviceRequest::SetNames { on } => {
            crate::agents::change_settings(core.project_store(), |s| {
                s.ondevice_names_off = !on;
                Ok(())
            })?;
        }
        OnDeviceRequest::Listen => {
            core.on_device().listen(core.sink()).await?;
            return Ok(Response::Ok(OkResponse::Ok));
        }
        OnDeviceRequest::Stop => {
            core.on_device().stop();
            return Ok(Response::Ok(OkResponse::Ok));
        }
    }
    Ok(Response::OnDevice(OnDeviceResponse::State(
        state(core).await,
    )))
}

async fn state(core: &Core) -> OnDeviceState {
    let can = core.on_device().can().await;
    OnDeviceState {
        dictation: can.dictation,
        model: can.model,
        names: names_on(core),
    }
}

/// Whether the person lets the computer's own model name tasks.
fn names_on(core: &Core) -> bool {
    core.project_store()
        .agent_settings()
        .map_or(true, |s| !s.ondevice_names_off)
}

/// The computer's own model's name and kind for a task, when it has one
/// and the person lets it name tasks; `None` sends the ask to Claude as
/// before.
pub(crate) async fn name(core: &Core, ask: NameAsk) -> Option<NamedTask> {
    if !names_on(core) || !core.on_device().can().await.model {
        return None;
    }
    match core.on_device().name_task(ask).await {
        Ok(named) => Some(named),
        Err(e) => {
            tracing::info!(
                "the computer's own model could not name the task: {}",
                e.message
            );
            None
        }
    }
}

#[cfg(test)]
mod tests;
