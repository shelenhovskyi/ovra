//! Pictures in a tool's result (a `Read` of a screenshot, a frame of a
//! video): the runtime hands each over as a [`RESULT_IMAGE`] line; the
//! core keeps it with the session's screenshots and leaves `{"shot":N}`
//! in its place, so the conversation shows what the agent looked at
//! (owner, 2026-12-08) and no transcript holds the picture itself. They
//! are kept apart from its screenshots: Reviews lists only those.

use base64::Engine as _;

use crate::Core;
use crate::protocol::agents::{AgentMessage, RESULT_IMAGE, SessionId};

/// What a kept picture is called.
const TITLE: &str = "What the agent looked at";

/// `message` with each picture line of a tool result kept by `core` and
/// replaced by `{"shot":N}`; `[image]` for one it could not keep (no
/// core, not base64, too large). Any other message as it is.
pub(super) fn keep(
    core: Option<&Core>,
    session: &SessionId,
    message: AgentMessage,
) -> AgentMessage {
    let AgentMessage::ToolResult {
        tool_use_id,
        output,
        is_error,
        parent,
    } = message
    else {
        return message;
    };
    let output = if output.contains(RESULT_IMAGE) {
        output
            .split('\n')
            .map(|line| match line.strip_prefix(RESULT_IMAGE) {
                None => line.to_owned(),
                Some(data) => kept(core, session, data)
                    .map_or_else(|| "[image]".to_owned(), |id| format!("{{\"shot\":{id}}}")),
            })
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        output
    };
    AgentMessage::ToolResult {
        tool_use_id,
        output,
        is_error,
        parent,
    }
}

fn kept(core: Option<&Core>, session: &SessionId, data: &str) -> Option<u64> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .ok()?;
    if !is_picture(&bytes) {
        return None;
    }
    core?
        .browser_state()
        .keep_looked(session, TITLE.to_owned(), &bytes)
}

/// PNG, JPEG, GIF or WebP, as the models read pictures.
fn is_picture(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(b"GIF8")
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP".as_slice()))
}
