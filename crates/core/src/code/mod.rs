//! Agents' scripts calling Ovra's own tools (`docs/specs/code-mode.md`).
//! The core decides which tools a script may call, records each call in
//! the activity log and keeps the project's secrets out of what comes back.

mod filter;

use std::time::Duration;

use serde_json::Value;

use crate::Core;
use crate::agents::{AgentHost, ToolRequest};
use crate::protocol::agents::{SessionId, ToolCall};
use crate::services::{BoxFuture, CodeHost, CodeLimits, CodeOutcome, ToolCaller};

pub use filter::{MAX_FILTER, filter_script};

/// Tools a script never calls: they wait for the person by their nature,
/// end the agent's turn, commit or merge the task's work, steer other
/// tasks, or run code themselves. The agent calls them directly. Any
/// other call that would put a card to the person is refused when it
/// comes to that ([`from_code`]), so a script makes only the calls that
/// pass unasked at the task's level.
const NOT_FROM_CODE: [&str; 9] = [
    "ask",
    "push",
    "commit",
    "merge",
    "request_review",
    "request_settings_change",
    "start_task",
    "message_task",
    "run_code",
];

tokio::task_local! {
    /// The session whose script makes the call being run.
    static FROM_CODE: SessionId;
}

/// Whether the call being run is one of `session`'s scripts' calls: such
/// a call may not wait for the person.
pub(crate) fn from_code(session: &SessionId) -> bool {
    FROM_CODE.try_with(|s| s == session).unwrap_or(false)
}

/// How far one script may go.
const LIMITS: CodeLimits = CodeLimits {
    time: Duration::from_secs(60),
    calls: 200,
    memory: 512 * 1024 * 1024,
};

/// The most characters of a result or of printed text an agent gets back.
const MAX_TEXT: usize = 20_000;

/// Whether a script may call the Ovra tool `name`.
pub fn callable_from_code(name: &str) -> bool {
    !NOT_FROM_CODE.contains(&name)
}

impl Core {
    /// Runs `code` for `caller`. It may call those of `functions` that
    /// [`callable_from_code`] lets; each call goes to `host` and is
    /// recorded in the activity log as the tool's own call.
    pub async fn run_code(
        &self,
        caller: &ToolCaller,
        code: &str,
        functions: &[String],
        host: &dyn CodeHost,
    ) -> CodeOutcome {
        let denied = self.claude_denied(caller).await;
        let functions: Vec<String> = functions
            .iter()
            .filter(|name| callable_from_code(name))
            .filter(|name| match &denied {
                Ok(rules) => !rules
                    .iter()
                    .any(|rule| crate::agents::claude_deny::denies_tool(rule, name)),
                // Rules Ovra cannot read deny everything.
                Err(()) => false,
            })
            .cloned()
            .collect();
        let recording = Recording {
            core: self,
            caller,
            host,
            functions: &functions,
        };
        let outcome = self
            .code_runner()
            .run(code, &functions, LIMITS, &recording)
            .await;
        let known = crate::audit::secret_values(self, &caller.project).await;
        let clean = |text: &str| -> String {
            let text = match known.as_deref() {
                Some(known) => crate::audit::without_known(text, known),
                // The values could not be read: drop what looks like one.
                None => crate::audit::redact_text(text),
            };
            cut(text)
        };
        CodeOutcome {
            result: match outcome.result {
                Ok(value) => Ok(clean_value(value, &clean)),
                Err(error) => Err(clean(&error)),
            },
            printed: clean(&outcome.printed),
        }
    }
}

impl Core {
    /// The `permissions.deny` rules of a Claude session's own settings,
    /// which refuse its direct calls of Ovra's tools, so its scripts' too
    /// (as ADR 0029 does for long runs); none for other agents.
    async fn claude_denied(&self, caller: &ToolCaller) -> Result<Vec<String>, ()> {
        // A session that is gone has no rules here: each call is refused.
        let Ok(Some(spec)) = self.sessions().find(&caller.session, |s| s.spec()) else {
            return Ok(Vec::new());
        };
        if spec.agent != crate::protocol::agents::AgentKind::Claude {
            return Ok(Vec::new());
        }
        let mut folders = vec![spec.cwd.clone()];
        if let Ok(project) = self.project_store().get(&caller.project) {
            folders.push(std::path::PathBuf::from(project.root));
        }
        let account = self.agent_runtime().account_dir(spec.config_dir.clone());
        crate::agents::claude_deny::all_rules(self, account, &folders)
            .await
            .map_err(|_| ())
    }
}

/// `value` with `clean` applied to every string in it, and the whole cut
/// to [`MAX_TEXT`] characters of JSON (a string then).
fn clean_value(value: Value, clean: &dyn Fn(&str) -> String) -> Value {
    fn walk(value: Value, clean: &dyn Fn(&str) -> String) -> Value {
        match value {
            Value::String(text) => Value::String(clean(&text)),
            Value::Array(items) => {
                Value::Array(items.into_iter().map(|v| walk(v, clean)).collect())
            }
            Value::Object(fields) => Value::Object(
                fields
                    .into_iter()
                    .map(|(k, v)| (clean(&k), walk(v, clean)))
                    .collect(),
            ),
            other => other,
        }
    }
    let value = walk(value, clean);
    let text = value.to_string();
    if text.chars().count() > MAX_TEXT {
        Value::String(cut(text))
    } else {
        value
    }
}

/// `text`, at most [`MAX_TEXT`] characters, saying how much was left out.
fn cut(text: String) -> String {
    let total = text.chars().count();
    if total <= MAX_TEXT {
        return text;
    }
    let kept: String = text.chars().take(MAX_TEXT).collect();
    format!("{kept}\n[cut: {} more characters]", total - MAX_TEXT)
}

/// Passes a script's calls to the host after checking and recording them.
struct Recording<'a> {
    core: &'a Core,
    caller: &'a ToolCaller,
    host: &'a dyn CodeHost,
    functions: &'a [String],
}

impl CodeHost for Recording<'_> {
    fn call<'a>(&'a self, name: &'a str, arguments: Value) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            if !self.functions.iter().any(|f| f == name) {
                return Err(format!(
                    "{name} cannot be called from code; call it directly"
                ));
            }
            let request = ToolRequest {
                name: format!("{}{name}", crate::orchestration::IDE_TOOL_PREFIX),
                input: arguments.clone(),
                call: ToolCall::default(),
                written: None,
            };
            // The same checks as the agent's own call, recorded with the
            // verdict; a stopped session's script makes no more calls.
            let host = AgentHost::new(
                self.caller.session.clone(),
                self.caller.project.clone(),
                self.core.sessions().clone(),
                self.core.sink(),
            );
            host.decide_from_code(&request).await?;
            // Work the call hands to its own tasks (a long run's process
            // asking for a key later) is not the script's call.
            FROM_CODE
                .scope(self.caller.session.clone(), self.host.call(name, arguments))
                .await
        })
    }
}
