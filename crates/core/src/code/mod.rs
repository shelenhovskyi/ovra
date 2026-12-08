//! Agents' scripts calling Ovra's own tools (`docs/specs/code-mode.md`).
//! The core decides which tools a script may call, records each call in
//! the activity log and keeps the project's secrets out of what comes back.

mod filter;
mod secret;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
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
const NOT_FROM_CODE: [&str; 10] = [
    "ask",
    "propose_agreement",
    "push",
    "commit",
    "merge",
    "request_review",
    "request_settings_change",
    "start_task",
    "message_task",
    "run_code",
];

/// Screen tools that only look: they still run after a step on the screen
/// failed, so a script can show what went wrong.
const LOOKS: [&str; 20] = [
    "browser_snapshot",
    "browser_screenshot",
    "browser_console",
    "browser_network",
    "browser_inspect",
    "browser_sizes",
    "browser_metrics",
    "browser_diff",
    "browser_audit",
    "browser_components",
    "browser_har",
    "browser_close",
    "simulator_list",
    "simulator_screenshot",
    "simulator_ui",
    "simulator_logs",
    "simulator_crashes",
    "desktop_snapshot",
    "desktop_screenshot",
    "desktop_close",
];

/// Whether `name` is a step on a screen (a page, a simulator, a desktop
/// app) that may change what is there: once one fails in a script, the
/// script's later steps on a screen are refused (`docs/specs/ui-guards.md`),
/// as they would land on a screen the script did not expect.
fn screen_step(name: &str) -> bool {
    ["browser_", "simulator_", "desktop_"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
        && !LOOKS.contains(&name)
}

/// A script's call being run: its session, and whether it came to a
/// point where it would have waited for the person.
#[derive(Debug)]
struct ScriptCall {
    session: SessionId,
    waits: Arc<AtomicBool>,
}

tokio::task_local! {
    static FROM_CODE: ScriptCall;
}

/// What a script hears when a call needs the person.
pub(crate) const NEEDS_THE_PERSON: &str = "this call needs the person's answer, which a script cannot wait for; make it directly, outside run_code";

/// Whether the call being run is one of `session`'s scripts' calls: such
/// a call may not wait for the person.
pub(crate) fn from_code(session: &SessionId) -> bool {
    FROM_CODE
        .try_with(|call| call.session == *session)
        .unwrap_or(false)
}

/// For a call of `session`'s script that comes to a card or to a wait on
/// one: notes that it would wait, so the script hears [`NEEDS_THE_PERSON`]
/// whatever the tool says, and returns true. False for any other call,
/// which goes on to ask as usual. A refusal this way is not the person's:
/// nothing may keep it as their answer.
pub(crate) fn script_would_wait(session: &SessionId) -> bool {
    FROM_CODE
        .try_with(|call| {
            let ours = call.session == *session;
            if ours {
                call.waits.store(true, Ordering::Relaxed);
            }
            ours
        })
        .unwrap_or(false)
}

/// Runs `call` as `session`'s script's call: its answer, and whether it
/// came to a point where it would have waited for the person.
#[cfg(test)]
pub(crate) async fn as_script_call<T>(
    session: SessionId,
    call: impl std::future::Future<Output = T>,
) -> (T, bool) {
    let waits = Arc::new(AtomicBool::new(false));
    let call = FROM_CODE.scope(
        ScriptCall {
            session,
            waits: waits.clone(),
        },
        call,
    );
    let answer = call.await;
    (answer, waits.load(Ordering::Relaxed))
}

/// [`NEEDS_THE_PERSON`] as a tool's error.
pub(crate) fn needs_the_person() -> crate::protocol::ProtocolError {
    crate::protocol::ProtocolError::new(crate::protocol::ErrorCode::Forbidden, NEEDS_THE_PERSON)
}

/// Locks `gate`, a lock held while the person is asked; a script's call
/// does not wait behind another call's card: `None` then.
pub(crate) async fn lock_gate<'a, T>(
    gate: &'a tokio::sync::Mutex<T>,
    session: &SessionId,
) -> Option<tokio::sync::MutexGuard<'a, T>> {
    if from_code(session) {
        let locked = gate.try_lock().ok();
        if locked.is_none() {
            script_would_wait(session);
        }
        locked
    } else {
        Some(gate.lock().await)
    }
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
        // A key's handle is for typing it on its own site.
        let mut functions = functions;
        if functions.iter().any(|f| f == secret::TYPES_IT) {
            functions.push(secret::SECRET.to_owned());
        }
        let recording = Recording {
            core: self,
            caller,
            host,
            functions: &functions,
            failed_step: std::sync::Mutex::default(),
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
    /// The first step on a screen that failed in this script.
    failed_step: std::sync::Mutex<Option<String>>,
}

impl Recording<'_> {
    fn failed_step(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.failed_step
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl CodeHost for Recording<'_> {
    fn call<'a>(&'a self, name: &'a str, arguments: Value) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let answer = self.checked_call(name, arguments).await;
            if answer.is_err() && screen_step(name) {
                self.failed_step().get_or_insert_with(|| name.to_owned());
            }
            answer
        })
    }
}

impl Recording<'_> {
    async fn checked_call(&self, name: &str, arguments: Value) -> Result<Value, String> {
        if !self.functions.iter().any(|f| f == name) {
            return Err(format!(
                "{name} cannot be called from code; call it directly"
            ));
        }
        if screen_step(name)
            && let Some(first) = self.failed_step().clone()
        {
            return Err(format!(
                "not run: {first} failed earlier in this script, so its later steps on the screen stop there. Look at the screen first (a screenshot or snapshot), then go on"
            ));
        }
        if name == secret::SECRET {
            return secret::handle(self.core, self.caller, &arguments).await;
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
        let call = ScriptCall {
            session: self.caller.session.clone(),
            waits: Arc::default(),
        };
        let waits = call.waits.clone();
        let answer = FROM_CODE
            .scope(call, async {
                // A key's handle becomes its value only here, after
                // the call was decided and recorded with the handle.
                let arguments = if secret::holds_handle(&arguments) {
                    secret::put_in(self.core, self.caller, name, arguments).await?
                } else {
                    arguments
                };
                self.host.call(name, arguments).await
            })
            .await;
        if waits.load(Ordering::Relaxed) {
            // Each tool words its refusal for the person's "no".
            return Err(NEEDS_THE_PERSON.to_owned());
        }
        answer
    }
}
