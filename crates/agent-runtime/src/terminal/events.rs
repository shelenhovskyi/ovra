//! What the hooks of a terminal session wrote (`hook.rs`), read back as
//! transcript messages and states. The agent can write that file too, so
//! every line is only data for the transcript: none of it decides anything,
//! and none of it is shown as the person's words.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use ovra_core::protocol::agents::{AgentMessage, AgentStatus, TurnUsage};
use ovra_core::services::AgentHost;
use serde_json::Value;

/// A line longer than this is skipped.
const MAX_LINE: usize = 1024 * 1024;
/// The most one read takes, so a busy file never holds up the session.
const MAX_READ: u64 = 1024 * 1024;
/// Past what the hook writes (`hook::MAX_EVENTS`, plus its last line), the
/// file was not written by Ovra's hooks alone.
const MAX_FILE: u64 = super::hook::MAX_EVENTS + 4 * 1024 * 1024 + 64 * 1024;

/// Reads the lines added to the events file since the last read, through
/// the handle Ovra opened when it made the file: whatever the agent puts
/// at the file's path later, this stays the same regular file.
#[derive(Debug)]
pub(crate) struct Tail {
    file: File,
    offset: u64,
    partial: Vec<u8>,
}

impl Tail {
    pub(crate) fn new(file: File) -> Self {
        Self {
            file,
            offset: 0,
            partial: Vec::new(),
        }
    }

    fn too_large() -> String {
        "the session's events file grew past what Ovra's hooks write, so Ovra stopped it".to_owned()
    }

    /// The complete lines added since the last call, parsed; a line that is
    /// not JSON is skipped. An error once the file is larger than the hooks
    /// ever write.
    pub(crate) fn read(&mut self) -> Result<Vec<Value>, String> {
        if self.file.metadata().is_ok_and(|m| m.len() > MAX_FILE) {
            return Err(Self::too_large());
        }
        let mut added = Vec::new();
        if self.file.seek(SeekFrom::Start(self.offset)).is_err()
            || (&self.file).take(MAX_READ).read_to_end(&mut added).is_err()
        {
            return Ok(Vec::new());
        }
        if self.offset + added.len() as u64 > MAX_FILE {
            return Err(Self::too_large());
        }
        self.offset += added.len() as u64;
        self.partial.extend_from_slice(&added);
        let Some(end) = self.partial.iter().rposition(|b| *b == b'\n') else {
            if self.partial.len() > MAX_LINE {
                self.partial.clear();
            }
            return Ok(Vec::new());
        };
        let rest = self.partial.split_off(end + 1);
        let complete = std::mem::replace(&mut self.partial, rest);
        Ok(complete
            .split(|b| *b == b'\n')
            .filter(|line| !line.is_empty() && line.len() <= MAX_LINE)
            .filter_map(|line| serde_json::from_slice(line).ok())
            .collect())
    }
}

/// Where the session is, from the events seen so far.
#[derive(Debug, Default)]
pub(crate) struct State {
    checked_in: bool,
}

impl State {
    /// Claude ran Ovra's hooks once, so it runs them.
    pub(crate) fn checked_in(&self) -> bool {
        self.checked_in
    }

    pub(crate) fn apply(&mut self, host: &AgentHost, event: &Value) {
        let text = |name: &str| event.get(name).and_then(Value::as_str).map(str::to_owned);
        match event.get("event").and_then(Value::as_str) {
            Some("SessionStart") => self.checked_in = true,
            // The prompt itself stays on the screen: the agent could write
            // this line, and the transcript would show it as the person's.
            Some("UserPromptSubmit") => {
                self.checked_in = true;
                host.status(AgentStatus::Working);
            }
            Some("PreToolUse") => {
                self.checked_in = true;
                let (Some(id), Some(name)) = (text("tool_use_id"), text("tool_name")) else {
                    return;
                };
                let input = event.get("tool_input").cloned().unwrap_or(Value::Null);
                let call = crate::tools::tool(&name, input.clone()).call;
                host.message(AgentMessage::ToolUse {
                    id: id.clone(),
                    name,
                    input,
                    call,
                    parent: None,
                });
                // A refused call gets no `PostToolUse`.
                if let Some(why) = text("denied") {
                    host.message(AgentMessage::ToolResult {
                        tool_use_id: id,
                        output: why,
                        is_error: true,
                        parent: None,
                    });
                }
            }
            Some("PostToolUse") => {
                let Some(id) = text("tool_use_id") else {
                    return;
                };
                let output = match event.get("tool_response") {
                    Some(Value::String(text)) => text.clone(),
                    Some(other) => other.to_string(),
                    None => String::new(),
                };
                host.message(AgentMessage::ToolResult {
                    tool_use_id: id,
                    output,
                    is_error: false,
                    parent: None,
                });
            }
            Some("Stop") => {
                if let Some(said) = text("last_assistant_message").filter(|t| !t.is_empty()) {
                    host.message(AgentMessage::AssistantText {
                        at_ms: None,
                        text: said,
                        parent: None,
                    });
                }
                host.message(AgentMessage::TurnEnd {
                    usage: TurnUsage::default(),
                    point: None,
                });
                host.status(AgentStatus::Idle);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn it_reads_only_complete_new_lines() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("events.jsonl");
        std::fs::write(&path, "").unwrap_or_else(|e| panic!("{e}"));
        let mut tail = Tail::new(File::open(&path).unwrap_or_else(|e| panic!("{e}")));
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap_or_else(|e| panic!("{e}"));
        file.write_all(b"{\"event\":\"SessionStart\"}\nnot json\n{\"event\":")
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            tail.read().unwrap_or_default(),
            vec![serde_json::json!({"event": "SessionStart"})]
        );
        file.write_all(b"\"Stop\"}\n")
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            tail.read().unwrap_or_default(),
            vec![serde_json::json!({"event": "Stop"})]
        );
        assert!(tail.read().is_ok_and(|e| e.is_empty()));
    }

    #[test]
    fn a_file_larger_than_the_hooks_write_ends_the_session() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("events.jsonl");
        let file = File::create(&path).unwrap_or_else(|e| panic!("{e}"));
        file.set_len(MAX_FILE + 1).unwrap_or_else(|e| panic!("{e}"));
        let mut tail = Tail::new(File::open(&path).unwrap_or_else(|e| panic!("{e}")));
        assert!(tail.read().is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_put_in_place_of_the_file_is_not_followed() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("events.jsonl");
        let other = dir.path().join("other");
        std::fs::write(&other, "{\"event\":\"Stop\"}\n").unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(&path, "").unwrap_or_else(|e| panic!("{e}"));
        let mut tail = Tail::new(File::open(&path).unwrap_or_else(|e| panic!("{e}")));
        std::fs::remove_file(&path).unwrap_or_else(|e| panic!("{e}"));
        std::os::unix::fs::symlink(&other, &path).unwrap_or_else(|e| panic!("{e}"));
        assert!(tail.read().is_ok_and(|e| e.is_empty()));
    }
}
