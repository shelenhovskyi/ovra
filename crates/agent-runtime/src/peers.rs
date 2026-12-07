//! Claude's own messaging between sessions stays out of Ovra's agents.
//! Messages from the person's other Claude sessions are refused at launch
//! (`crossSessionInbound`, [`crate::launch`]); here the `PreToolUse` hook
//! refuses `ListAgents` and every `SendMessage` except to the session's
//! own subagents, which Claude uses to go on with one. An agent reaches
//! other tasks through Ovra's tools instead, where the person sees it
//! (`list_tasks`, `message_task`, the task board).

use std::collections::BTreeSet;

use serde_json::Value;

use crate::policy::Verdict;

/// The fields of a `SendMessage` call Claude 2.1.337 sends.
const SEND_FIELDS: [&str; 7] = [
    "to",
    "message",
    "summary",
    "type",
    "recipient",
    "recipient_kind",
    "content",
];

/// Whether `name` can only be a subagent's own name or id.
fn plain(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Most names and ids one session keeps for its subagents.
const MAX_OWN: usize = 512;

/// What the agent reads when Ovra refuses a call to another session.
pub(crate) const REFUSED: &str = "Ovra's agents do not list or message other Claude sessions. \
     SendMessage reaches only the subagents you started, by the name or agentId the Agent tool \
     gave. For another task of this project a lead uses list_tasks, read_task and message_task; \
     a part asks its lead on the task board. Work in another project is start_task's.";

/// The subagents a session started, by the name it gave and the id Claude
/// answered with.
#[derive(Debug, Default)]
pub(crate) struct Peers {
    own: BTreeSet<String>,
}

impl Peers {
    /// Notes the subagent a successful `Agent` (or `Task`) call started,
    /// from its `PostToolUse` hook input. A refused or failed call starts
    /// none, so its name never becomes the session's.
    pub(crate) fn after(&mut self, hook: &Value) {
        let event = hook.get("hook_event_name").and_then(Value::as_str);
        let tool = hook.get("tool_name").and_then(Value::as_str);
        if event != Some("PostToolUse")
            || !matches!(tool, Some("Agent" | "Task"))
            || self.own.len() >= MAX_OWN
        {
            return;
        }
        let name = hook.pointer("/tool_input/name").and_then(Value::as_str);
        let id = hook
            .pointer("/tool_response/agentId")
            .and_then(Value::as_str);
        // Only plain names: never `*` or anything that reads as another
        // session's address.
        self.own.extend(
            [name, id]
                .into_iter()
                .flatten()
                .filter(|s| plain(s))
                .map(str::to_owned),
        );
    }

    /// Ovra's answer to the call a `PreToolUse` hook input names, when it
    /// reaches past the session: `None` for every other call.
    pub(crate) fn verdict(&self, hook: &Value) -> Option<Verdict> {
        match hook.get("tool_name").and_then(Value::as_str)? {
            "ListAgents" => Some(Verdict::Deny(REFUSED.to_owned())),
            // Claude 2.1.337 sends `to` and the same as `recipient`, with
            // `recipient_kind` "agent": each one given must name one of
            // the session's own subagents, and a field Ovra does not know
            // (a newer way to address) refuses it.
            "SendMessage" => {
                let input = hook.get("tool_input").and_then(Value::as_object)?;
                let known = input.keys().all(|k| SEND_FIELDS.contains(&k.as_str()));
                let kind = input.get("recipient_kind");
                let named: Vec<&Value> = ["to", "recipient"]
                    .into_iter()
                    .filter_map(|field| input.get(field))
                    .collect();
                let own = known
                    && kind.is_none_or(|k| k == "agent")
                    && input.get("type").is_none_or(|t| t == "message")
                    && !named.is_empty()
                    && named
                        .iter()
                        .all(|v| v.as_str().is_some_and(|n| self.own.contains(n)));
                (!own).then(|| Verdict::Deny(REFUSED.to_owned()))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn pre(tool: &str, input: Value) -> Value {
        json!({"hook_event_name": "PreToolUse", "tool_name": tool, "tool_input": input})
    }

    fn denied(peers: &Peers, tool: &str, input: Value) -> bool {
        matches!(peers.verdict(&pre(tool, input)), Some(Verdict::Deny(_)))
    }

    #[test]
    fn other_sessions_are_neither_listed_nor_messaged() {
        let peers = Peers::default();
        assert!(denied(&peers, "ListAgents", json!({})));
        assert!(denied(
            &peers,
            "SendMessage",
            json!({"to": "api-worker", "message": "hi"})
        ));
        assert!(denied(
            &peers,
            "SendMessage",
            json!({"to": "*", "message": "hi"})
        ));
        assert!(denied(&peers, "SendMessage", json!({"message": "hi"})));
        assert_eq!(peers.verdict(&pre("Read", json!({"file_path": "a"}))), None);
    }

    #[test]
    fn the_sessions_own_subagents_take_messages_by_name_or_id() {
        let mut peers = Peers::default();
        peers.after(&json!({
            "hook_event_name": "PostToolUse", "tool_name": "Agent",
            "tool_input": {"name": "helper", "prompt": "x", "run_in_background": true},
            "tool_response": {"status": "async_launched", "agentId": "a1b2c3"}
        }));
        assert!(!denied(
            &peers,
            "SendMessage",
            json!({"to": "helper", "message": "ping"})
        ));
        assert!(!denied(
            &peers,
            "SendMessage",
            json!({"to": "a1b2c3", "recipient": "a1b2c3", "message": "ping"})
        ));
        assert!(denied(
            &peers,
            "SendMessage",
            json!({"to": "a1b2c3", "recipient": "api-worker", "message": "ping"})
        ));
        assert!(denied(
            &peers,
            "SendMessage",
            json!({"to": "helper2", "message": "ping"})
        ));
        // Only a call that ran starts a subagent.
        peers.after(&json!({
            "hook_event_name": "PostToolUseFailure", "tool_name": "Agent",
            "tool_input": {"name": "failed"}, "tool_response": {"agentId": "c"}
        }));
        assert!(denied(
            &peers,
            "SendMessage",
            json!({"to": "failed", "message": "ping"})
        ));
        peers.after(&json!({
            "hook_event_name": "PostToolUse", "tool_name": "Bash",
            "tool_input": {"name": "x"}, "tool_response": {"agentId": "b"}
        }));
        assert!(denied(
            &peers,
            "SendMessage",
            json!({"to": "b", "message": "ping"})
        ));
        assert!(denied(&peers, "ListAgents", json!({})));
        // As Claude 2.1.337 sends it.
        let live = json!({"to": "a1b2c3", "message": "ping", "summary": "s", "type": "message",
            "recipient": "a1b2c3", "recipient_kind": "agent", "content": "ping"});
        assert!(!denied(&peers, "SendMessage", live.clone()));
        let mut other_kind = live.clone();
        other_kind["recipient_kind"] = json!("session");
        assert!(denied(&peers, "SendMessage", other_kind));
        let mut broadcast = live.clone();
        broadcast["type"] = json!("broadcast");
        assert!(denied(&peers, "SendMessage", broadcast));
        let mut new_field = live;
        new_field["peer"] = json!("uds:/tmp/x");
        assert!(denied(&peers, "SendMessage", new_field));
    }

    #[test]
    fn a_subagent_name_never_opens_another_sessions_address() {
        let mut peers = Peers::default();
        for name in ["*", "uds:/tmp/cc-socks-0/x", "box/one", "", "a b"] {
            peers.after(&json!({
                "hook_event_name": "PostToolUse", "tool_name": "Agent",
                "tool_input": {"name": name}, "tool_response": {"agentId": name}
            }));
            assert!(
                denied(&peers, "SendMessage", json!({"to": name, "message": "hi"})),
                "{name}"
            );
        }
    }
}
