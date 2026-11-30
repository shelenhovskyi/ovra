//! What the hooks of a terminal session wrote (`hook.rs`), read back as
//! transcript messages and states. The agent can write that file too, so
//! every line is only data for the transcript: none of it decides anything.

use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

use ovra_core::protocol::agents::{AgentMessage, AgentStatus, MessageFrom, TurnUsage};
use ovra_core::services::AgentHost;
use serde_json::Value;

/// A line longer than this is skipped.
const MAX_LINE: usize = 1024 * 1024;

/// Reads the lines added to the events file since the last read.
#[derive(Debug)]
pub(crate) struct Tail {
    path: PathBuf,
    offset: u64,
    partial: Vec<u8>,
}

impl Tail {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self {
            path,
            offset: 0,
            partial: Vec::new(),
        }
    }

    /// The complete lines added since the last call, parsed; a line that is
    /// not JSON is skipped.
    pub(crate) fn read(&mut self) -> Vec<Value> {
        let Ok(mut file) = std::fs::File::open(&self.path) else {
            return Vec::new();
        };
        let mut added = Vec::new();
        if file.seek(SeekFrom::Start(self.offset)).is_err() || file.read_to_end(&mut added).is_err()
        {
            return Vec::new();
        }
        self.offset += added.len() as u64;
        self.partial.extend_from_slice(&added);
        let Some(end) = self.partial.iter().rposition(|b| *b == b'\n') else {
            if self.partial.len() > MAX_LINE {
                self.partial.clear();
            }
            return Vec::new();
        };
        let rest = self.partial.split_off(end + 1);
        let complete = std::mem::replace(&mut self.partial, rest);
        complete
            .split(|b| *b == b'\n')
            .filter(|line| !line.is_empty() && line.len() <= MAX_LINE)
            .filter_map(|line| serde_json::from_slice(line).ok())
            .collect()
    }
}

/// Where the session is, from the events seen so far.
#[derive(Debug, Default)]
pub(crate) struct State {
    checked_in: bool,
    /// Prompts Ovra pasted that Claude has not reported yet: they are in
    /// the transcript already.
    pending: usize,
}

impl State {
    /// Claude ran Ovra's hooks once, so it runs them.
    pub(crate) fn checked_in(&self) -> bool {
        self.checked_in
    }

    /// Ovra pasted a prompt.
    pub(crate) fn sent(&mut self) {
        self.pending += 1;
    }

    pub(crate) fn apply(&mut self, host: &AgentHost, event: &Value) {
        let text = |name: &str| event.get(name).and_then(Value::as_str).map(str::to_owned);
        match event.get("event").and_then(Value::as_str) {
            Some("SessionStart") => self.checked_in = true,
            Some("UserPromptSubmit") => {
                self.checked_in = true;
                if self.pending > 0 {
                    self.pending -= 1;
                } else if let Some(prompt) = text("prompt") {
                    // The person typed it on the screen.
                    host.message(AgentMessage::UserText {
                        text: prompt,
                        from: MessageFrom::Person,
                    });
                }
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
                        text: said,
                        parent: None,
                    });
                }
                host.message(AgentMessage::TurnEnd {
                    usage: TurnUsage::default(),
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
        let mut tail = Tail::new(path.clone());
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap_or_else(|e| panic!("{e}"));
        file.write_all(b"{\"event\":\"SessionStart\"}\nnot json\n{\"event\":")
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            tail.read(),
            vec![serde_json::json!({"event": "SessionStart"})]
        );
        file.write_all(b"\"Stop\"}\n")
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(tail.read(), vec![serde_json::json!({"event": "Stop"})]);
        assert!(tail.read().is_empty());
    }
}
