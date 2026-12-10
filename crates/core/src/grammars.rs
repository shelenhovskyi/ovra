//! Language grammars fetched on first use (`grammars.*`,
//! `docs/specs/grammars-on-demand.md`). The pins in
//! `languages/downloads.json` are built into the core, so no front end can
//! make it fetch anything else; what the [`PinnedFiles`] service returns is
//! checked against the pin again before it reaches the editor.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use base64::Engine as _;
use sha2::{Digest, Sha256};

use crate::Core;
use crate::protocol::grammars::{GrammarsRequest, GrammarsResponse};
use crate::protocol::{ErrorCode, ProtocolError, Response};
use crate::services::Pinned;

#[cfg(test)]
mod tests;

/// The grammars the editor fetches, by the file name a language gives.
static PINS: LazyLock<BTreeMap<String, Pinned>> = LazyLock::new(|| {
    // A broken file is caught by the tests; here it only means no downloads.
    serde_json::from_str(include_str!("../../../languages/downloads.json")).unwrap_or_default()
});

pub(crate) async fn handle(
    core: &Core,
    request: GrammarsRequest,
) -> Result<Response, ProtocolError> {
    let GrammarsRequest::Get { file } = request;
    let pin = PINS
        .get(&file)
        .cloned()
        .ok_or_else(|| ProtocolError::new(ErrorCode::NotFound, format!("no grammar {file}")))?;
    fetch(core, &file, pin).await
}

/// The bytes of `pin` from the service, if they match it.
async fn fetch(core: &Core, file: &str, pin: Pinned) -> Result<Response, ProtocolError> {
    let service = core.pinned().clone();
    let bytes = {
        let pin = pin.clone();
        tokio::task::spawn_blocking(move || service.get(&pin))
            .await
            .map_err(|e| ProtocolError::new(ErrorCode::Internal, e.to_string()))??
    };
    if !matches(&pin, &bytes) {
        return Err(ProtocolError::new(
            ErrorCode::Internal,
            format!("the grammar {file} did not match its pinned hash"),
        ));
    }
    Ok(Response::Grammars(GrammarsResponse::Grammar {
        base64: base64::engine::general_purpose::STANDARD.encode(bytes),
    }))
}

/// Whether `bytes` are exactly the pinned file.
fn matches(pin: &Pinned, bytes: &[u8]) -> bool {
    u64::try_from(bytes.len()).is_ok_and(|n| n == pin.size) && hex_sha256(bytes) == pin.sha256
}

fn hex_sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
