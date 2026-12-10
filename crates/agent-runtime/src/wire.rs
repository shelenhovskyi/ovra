//! The stream-json lines `claude` reads and writes
//! (`docs/specs/claude-cli-protocol.md`). Parsing is lenient: unknown types
//! and fields are ignored, so newer CLI versions can add to the protocol.

use ovra_core::protocol::agents::{
    AgentMessage, Billing, CompactTrigger, ContextBreakdown, ContextPart, ContextPartKind,
    PassportServer, PlanWindow, ResumePoint, SessionPassport, TurnUsage,
};
use ovra_core::protocol::agents::{BackgroundKind, BackgroundOutput, RESULT_IMAGE};
use ovra_core::protocol::permissions::PermissionReason;
use ovra_core::services::{AgentImage, BackgroundTask};
use serde_json::{Value, json};

/// Request id of our `initialize` control request.
pub(crate) const INIT_ID: &str = "init";
/// Callback id of the `PreToolUse` hook registered at `initialize`.
pub(crate) const POLICY_HOOK: &str = "ovra_policy";
/// The hook after each call, registered for `PostToolUse` and
/// `PostToolUseFailure` (a command whose program Ovra stopped usually
/// fails): tells the agent when Ovra stopped a program its call started
/// (`docs/specs/stuck-commands.md`).
pub(crate) const AFTER_HOOK: &str = "ovra_after";
/// The name of Ovra's in-process MCP server in `--mcp-config`.
pub(crate) const IDE_SERVER: &str = "ovra";

/// What one stdout line means to the driver.
#[derive(Debug, PartialEq)]
pub(crate) enum Incoming {
    /// `system/init`: the session is up and works on the turn, billed as
    /// `billing` says (a cloud provider's name is left empty here), with
    /// the tools of the project's own MCP servers (`mcp__<server>__<tool>`,
    /// not Ovra's own).
    Started {
        billing: Option<Billing>,
        tools: Vec<String>,
        /// The version, model, MCP servers and commands it reported; the
        /// runtime adds the rule files.
        passport: SessionPassport,
        /// The Claude session it works in; after `/clear` a new one.
        session: Option<String>,
        /// The permission mode it runs in (`permissionMode`), such as
        /// `default` or `auto`.
        permission_mode: Option<String>,
    },
    /// `system/permission_denied`: the CLI refused the call `tool_use_id`;
    /// `classifier` when Claude's auto mode check stopped it, for
    /// `reason` (ADR 0032).
    Denied {
        tool_use_id: String,
        classifier: bool,
        reason: String,
    },
    /// `conversation_reset`: a new conversation started in the process
    /// (`/clear`, a fresh context after plan mode), whose session id the
    /// next `system/init` gives.
    Cleared,
    /// `system/compact_boundary`: the CLI summarized the conversation.
    Compacted {
        trigger: CompactTrigger,
        tokens_before: Option<u64>,
    },
    /// `rate_limit_event`: the plan's usage limit, `rejected` once reached,
    /// and when its window resets (ms since the Unix epoch), if it says.
    RateLimit {
        rejected: bool,
        resets_at_ms: Option<u64>,
    },
    /// `system/background_tasks_changed`: everything the session runs in
    /// the background now, the whole set on each change.
    Background(Vec<BackgroundTask>),
    /// Transcript entries from an `assistant` or `user` message, and for
    /// the agent's own reply (not a subagent's) where its conversation
    /// stands after it (`docs/specs/rewind.md`).
    Messages(Vec<AgentMessage>, Option<ResumePoint>),
    /// The next piece of the text the agent is writing
    /// (`--include-partial-messages`); not a subagent's.
    TextDelta(String),
    /// `result`: the turn ended, with an error when it failed, or
    /// `interrupted` when an interrupt stopped it (no failure). The cost is
    /// the session's total so far.
    TurnEnd {
        usage: TurnUsage,
        interrupted: bool,
        error: Option<String>,
    },
    /// The CLI asks whether a tool call may run.
    CanUseTool {
        request_id: String,
        tool: String,
        input: Value,
        title: Option<String>,
        /// Why the CLI's rules ask (`decision_reason`, `decision_reason_type`).
        reason: Option<PermissionReason>,
    },
    /// The CLI runs one of our hooks.
    Hook {
        request_id: String,
        callback_id: String,
        input: Value,
    },
    /// A JSON-RPC message for one of the in-process MCP servers Ovra passed.
    Mcp {
        request_id: String,
        server: String,
        message: Value,
    },
    /// A control request we do not handle; answered with an error.
    UnknownControl { request_id: String, subtype: String },
    /// The CLI answers one of our control requests.
    ControlResponse {
        request_id: String,
        error: Option<String>,
        /// What a successful request answered (`Null` if nothing).
        response: Value,
    },
    /// The CLI no longer needs an answer to one of its requests.
    Cancel { request_id: String },
    /// Anything else, including lines that are not JSON.
    Ignored,
}

fn str_field(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// Who pays, from `system/init` of Claude Code 2.1.331: `served_by_anthropic`
/// is false behind a cloud provider; otherwise `apiKeySource` is `none` on a
/// Claude plan and names the key's source (`ANTHROPIC_API_KEY`,
/// `apiKeyHelper`, a Console login) when an API key pays.
fn billing(init: &Value) -> Option<Billing> {
    if init.get("served_by_anthropic").and_then(Value::as_bool) == Some(false) {
        return Some(Billing::Cloud {
            provider: String::new(),
        });
    }
    match init.get("apiKeySource")?.as_str()? {
        "none" => Some(Billing::Subscription),
        "" => None,
        _ => Some(Billing::ApiKey),
    }
}

fn server_tools(init: &Value) -> Vec<String> {
    init.get("tools")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|t| t.starts_with("mcp__") && !t.starts_with(&format!("mcp__{IDE_SERVER}__")))
        .map(str::to_owned)
        .collect()
}

/// The most MCP servers a passport lists: the rest are not worth a line each.
const MAX_PASSPORT_SERVERS: usize = 50;

/// The most commands a passport lists, and the longest name kept.
const MAX_PASSPORT_COMMANDS: usize = 300;
const MAX_COMMAND_NAME: usize = 64;

/// The names in `init`'s list `key`, as strings.
fn names<'a>(init: &'a Value, key: &str) -> impl Iterator<Item = &'a str> {
    init.get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

/// The commands and skills a message can start with, without the ones only
/// the CLI's own terminal runs (`terminal_slash_commands`) and names no one
/// could type as one word.
fn commands(init: &Value) -> Vec<String> {
    let terminal: Vec<&str> = names(init, "terminal_slash_commands").collect();
    let mut out: Vec<String> = Vec::new();
    for name in names(init, "slash_commands") {
        let name = name.trim_start_matches('/');
        let typable = !name.is_empty()
            && name.len() <= MAX_COMMAND_NAME
            && !name.starts_with('_')
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'));
        if typable && !terminal.contains(&name) && !out.iter().any(|n| n == name) {
            out.push(name.to_owned());
        }
        if out.len() == MAX_PASSPORT_COMMANDS {
            break;
        }
    }
    out
}

/// What `system/init` says the process runs with. The project's own MCP
/// servers only: Ovra's are its own business.
fn passport(init: &Value) -> SessionPassport {
    let servers = init
        .get("mcp_servers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|server| {
            Some(PassportServer {
                name: str_field(server, "name")?,
                status: str_field(server, "status").unwrap_or_default(),
            })
        })
        .filter(|server| server.name != IDE_SERVER)
        .take(MAX_PASSPORT_SERVERS)
        .collect();
    SessionPassport {
        version: str_field(init, "claude_code_version").filter(|v| !v.is_empty()),
        model: str_field(init, "model").filter(|m| !m.is_empty()),
        rules: Vec::new(),
        servers,
        commands: commands(init),
    }
}

pub(crate) fn parse(line: &str) -> Incoming {
    let Ok(v) = serde_json::from_str::<Value>(line) else {
        return Incoming::Ignored;
    };
    let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "system" => match v.get("subtype").and_then(Value::as_str) {
            Some("init") => Incoming::Started {
                billing: billing(&v),
                tools: server_tools(&v),
                passport: passport(&v),
                session: str_field(&v, "session_id").filter(|id| !id.is_empty()),
                permission_mode: str_field(&v, "permissionMode"),
            },
            Some("compact_boundary") => {
                let meta = v.get("compact_metadata").unwrap_or(&Value::Null);
                Incoming::Compacted {
                    trigger: match meta.get("trigger").and_then(Value::as_str) {
                        Some("manual") => CompactTrigger::Manual,
                        _ => CompactTrigger::Auto,
                    },
                    tokens_before: meta.get("pre_tokens").and_then(Value::as_u64),
                }
            }
            Some("background_tasks_changed") => Incoming::Background(background(&v)),
            Some("permission_denied") => match str_field(&v, "tool_use_id") {
                Some(tool_use_id) => Incoming::Denied {
                    tool_use_id,
                    classifier: str_field(&v, "decision_reason_type").as_deref()
                        == Some("classifier"),
                    reason: str_field(&v, "decision_reason")
                        .or_else(|| str_field(&v, "message"))
                        .unwrap_or_default(),
                },
                None => Incoming::Ignored,
            },
            _ => Incoming::Ignored,
        },
        "assistant" | "user" => Incoming::Messages(messages(&v), point(&v)),
        "stream_event" => text_delta(&v),
        "result" => turn_end(&v),
        "rate_limit_event" => rate_limit(&v),
        "conversation_reset" => Incoming::Cleared,
        "control_request" => control_request(&v),
        "control_response" => {
            let response = v.get("response").unwrap_or(&Value::Null);
            let Some(request_id) = str_field(response, "request_id") else {
                return Incoming::Ignored;
            };
            let error = match response.get("subtype").and_then(Value::as_str) {
                Some("success") => None,
                _ => Some(str_field(response, "error").unwrap_or_else(|| "failed".to_owned())),
            };
            let answer = response.get("response").cloned().unwrap_or(Value::Null);
            Incoming::ControlResponse {
                request_id,
                error,
                response: answer,
            }
        }
        "control_cancel_request" => match str_field(&v, "request_id") {
            Some(request_id) => Incoming::Cancel { request_id },
            None => Incoming::Ignored,
        },
        _ => Incoming::Ignored,
    }
}

fn control_request(v: &Value) -> Incoming {
    let (Some(request_id), Some(request)) = (str_field(v, "request_id"), v.get("request")) else {
        return Incoming::Ignored;
    };
    let subtype = str_field(request, "subtype").unwrap_or_default();
    match subtype.as_str() {
        "can_use_tool" => match str_field(request, "tool_name") {
            Some(tool) => Incoming::CanUseTool {
                request_id,
                tool,
                input: request.get("input").cloned().unwrap_or(json!({})),
                title: str_field(request, "title").or_else(|| str_field(request, "description")),
                reason: str_field(request, "decision_reason").map(|text| PermissionReason {
                    text,
                    kind: str_field(request, "decision_reason_type"),
                }),
            },
            None => Incoming::UnknownControl {
                request_id,
                subtype,
            },
        },
        "mcp_message" => Incoming::Mcp {
            request_id,
            server: str_field(request, "server_name").unwrap_or_default(),
            message: request.get("message").cloned().unwrap_or(Value::Null),
        },
        "hook_callback" => Incoming::Hook {
            request_id,
            callback_id: str_field(request, "callback_id").unwrap_or_default(),
            input: request.get("input").cloned().unwrap_or(Value::Null),
        },
        _ => Incoming::UnknownControl {
            request_id,
            subtype,
        },
    }
}

/// A `content_block_delta` with text, as the Messages API streams it. Tool
/// input and thinking deltas are left out: their complete blocks follow.
fn text_delta(v: &Value) -> Incoming {
    let top_level = v.get("parent_tool_use_id").is_none_or(Value::is_null);
    let event = v.get("event").unwrap_or(&Value::Null);
    let delta = event.get("delta").unwrap_or(&Value::Null);
    match (
        str_field(event, "type").as_deref(),
        str_field(delta, "type").as_deref(),
        str_field(delta, "text"),
    ) {
        (Some("content_block_delta"), Some("text_delta"), Some(text))
            if top_level && !text.is_empty() =>
        {
            Incoming::TextDelta(text)
        }
        _ => Incoming::Ignored,
    }
}

/// Where an `assistant` message of the agent's own leaves its
/// conversation: what `--resume-session-at` continues from.
fn point(v: &Value) -> Option<ResumePoint> {
    let own = v.get("type").and_then(Value::as_str) == Some("assistant")
        && v.get("parent_tool_use_id").is_none_or(Value::is_null);
    Some(ResumePoint {
        conversation: str_field(v, "session_id").filter(|_| own)?,
        message: str_field(v, "uuid")?,
    })
}

/// Text and tool calls of an `assistant` message, tool results of a `user`
/// message. User text is skipped: the core records what it sent.
fn messages(v: &Value) -> Vec<AgentMessage> {
    let parent = str_field(v, "parent_tool_use_id");
    let Some(content) = v.pointer("/message/content").and_then(Value::as_array) else {
        return Vec::new();
    };
    let assistant = v.get("type").and_then(Value::as_str) == Some("assistant");
    content
        .iter()
        .filter_map(|block| {
            let kind = block.get("type").and_then(Value::as_str)?;
            match (assistant, kind) {
                (true, "text") => Some(AgentMessage::AssistantText {
                    at_ms: None,
                    text: str_field(block, "text")?,
                    parent: parent.clone(),
                }),
                (true, "tool_use") => {
                    let name = str_field(block, "name")?;
                    let input = block.get("input").cloned().unwrap_or(json!({}));
                    Some(AgentMessage::ToolUse {
                        id: str_field(block, "id")?,
                        call: crate::tools::tool(&name, input.clone()).call,
                        name,
                        input,
                        parent: parent.clone(),
                    })
                }
                (false, "tool_result") => Some(AgentMessage::ToolResult {
                    tool_use_id: str_field(block, "tool_use_id")?,
                    output: tool_output(block.get("content")),
                    is_error: block.get("is_error").and_then(Value::as_bool) == Some(true),
                    parent: parent.clone(),
                }),
                _ => None,
            }
        })
        .collect()
}

/// A tool result's content is a string or a list of blocks.
fn tool_output(content: Option<&Value>) -> String {
    match content {
        // Only a real picture block becomes a picture line: text that looks like one does not.
        Some(Value::String(s)) => s.replace(RESULT_IMAGE, "[image]"),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .map(|b| match b.get("type").and_then(Value::as_str) {
                Some("text") => str_field(b, "text")
                    .unwrap_or_default()
                    .replace(RESULT_IMAGE, "[image]"),
                // A picture goes to the core whole, which keeps it for the person to see.
                Some("image") => match b.pointer("/source/data").and_then(Value::as_str) {
                    Some(data)
                        if b.pointer("/source/type").and_then(Value::as_str) == Some("base64") =>
                    {
                        format!("{RESULT_IMAGE}{data}")
                    }
                    _ => "[image]".to_owned(),
                },
                Some(other) => format!("[{other}]"),
                None => String::new(),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// What the conversation fills after the turn: everything the last model
/// call read and wrote (`usage.iterations`, newest last).
fn context_tokens(v: &Value) -> Option<u64> {
    let last = v.pointer("/usage/iterations")?.as_array()?.last()?;
    let n = |key: &str| last.get(key).and_then(Value::as_u64).unwrap_or(0);
    let total = n("input_tokens")
        + n("cache_creation_input_tokens")
        + n("cache_read_input_tokens")
        + n("output_tokens");
    (total > 0).then_some(total)
}

/// Tokens the turn spent beyond its own loop's `usage`: all models' usage
/// since the last result (`model_usage_since_last_result`, which counts
/// subagents too) less the main loop's.
fn helper_tokens(v: &Value, main: &TurnUsage) -> u64 {
    let Some(models) = v
        .get("model_usage_since_last_result")
        .and_then(Value::as_object)
    else {
        return 0;
    };
    let all: u64 = models
        .values()
        .flat_map(|m| {
            [
                "inputTokens",
                "outputTokens",
                "cacheReadInputTokens",
                "cacheCreationInputTokens",
            ]
            .map(|k| m.get(k).and_then(Value::as_u64).unwrap_or(0))
        })
        .sum();
    all.saturating_sub(main.input_tokens + main.output_tokens)
}

/// The largest context of the models the turn used (`modelUsage`).
fn context_window(v: &Value) -> Option<u64> {
    v.get("modelUsage")?
        .as_object()?
        .values()
        .filter_map(|m| m.get("contextWindow").and_then(Value::as_u64))
        .max()
}

fn turn_end(v: &Value) -> Incoming {
    let tokens = |key: &str| {
        v.pointer(&format!("/usage/{key}"))
            .and_then(Value::as_u64)
            .unwrap_or(0)
    };
    let cost_micro_usd = v
        .get("total_cost_usd")
        .and_then(Value::as_f64)
        .filter(|c| c.is_finite() && *c >= 0.0)
        .map(|c| (c * 1_000_000.0).round() as u64);
    let usage = TurnUsage {
        input_tokens: tokens("input_tokens")
            + tokens("cache_creation_input_tokens")
            + tokens("cache_read_input_tokens"),
        output_tokens: tokens("output_tokens"),
        cost_micro_usd,
        context_tokens: context_tokens(v),
        context_window: context_window(v),
        helper_tokens: 0,
        busy_ms: v.get("duration_ms").and_then(Value::as_u64).unwrap_or(0),
    };
    let usage = TurnUsage {
        helper_tokens: helper_tokens(v, &usage),
        ..usage
    };
    let failed = v.get("is_error").and_then(Value::as_bool) == Some(true)
        || v.get("subtype")
            .and_then(Value::as_str)
            .is_some_and(|s| s != "success");
    // An interrupt ends the turn with `error_during_execution` and a terminal
    // reason such as `aborted_tools` or `aborted_streaming`.
    let interrupted = failed
        && v.get("terminal_reason")
            .and_then(Value::as_str)
            .is_some_and(|r| r.starts_with("aborted"));
    let error = (failed && !interrupted).then(|| {
        let reason = match v.get("subtype").and_then(Value::as_str) {
            Some("error_max_budget_usd") => Some("The turn stopped: it reached its budget."),
            Some("error_max_turns") => Some("The turn stopped: it reached its turn limit."),
            _ => None,
        };
        reason
            .map(str::to_owned)
            .or_else(|| str_field(v, "result").filter(|r| !r.is_empty()))
            .unwrap_or_else(|| "The turn failed.".to_owned())
    });
    Incoming::TurnEnd {
        usage,
        interrupted,
        error,
    }
}

fn rate_limit(v: &Value) -> Incoming {
    let Some(info) = v.get("rate_limit_info") else {
        return Incoming::Ignored;
    };
    Incoming::RateLimit {
        rejected: info.get("status").and_then(Value::as_str) == Some("rejected"),
        resets_at_ms: info
            .get("resetsAt")
            .and_then(Value::as_u64)
            .map(|s| s.saturating_mul(1000)),
    }
}

/// The reset time in an older CLI's limit failure, `Claude AI usage limit
/// reached|<seconds>`, in ms since the Unix epoch.
pub(crate) fn limit_reset_in(error: &str) -> Option<u64> {
    let (words, at) = error.rsplit_once('|')?;
    if !words.to_lowercase().contains("limit") {
        return None;
    }
    at.trim()
        .parse::<u64>()
        .ok()
        .map(|s| s.saturating_mul(1000))
}

// Lines Ovra writes.

pub(crate) fn initialize() -> Value {
    json!({"type": "control_request", "request_id": INIT_ID, "request": {
        "subtype": "initialize",
        "hooks": {
            "PreToolUse": [{"matcher": null, "hookCallbackIds": [POLICY_HOOK]}],
            "PostToolUse": [{"matcher": null, "hookCallbackIds": [AFTER_HOOK]}],
            "PostToolUseFailure": [{"matcher": null, "hookCallbackIds": [AFTER_HOOK]}],
        },
    }})
}

/// The answer to the [`AFTER_HOOK`] for `event` (`PostToolUse`, or
/// `PostToolUseFailure` for a call that failed): Ovra's `note` for the
/// agent, if it has one.
pub(crate) fn after_tool(event: &str, note: Option<&str>) -> Value {
    match note {
        Some(note) => json!({"hookSpecificOutput": {
            "hookEventName": event,
            "additionalContext": note,
        }}),
        None => json!({}),
    }
}

/// A user message: its text, then its images as base64 image blocks.
pub(crate) fn user(text: &str, images: &[AgentImage]) -> Value {
    if images.is_empty() {
        return json!({"type": "user", "message": {"role": "user", "content": text}});
    }
    let mut content = vec![json!({"type": "text", "text": text})];
    content.extend(images.iter().map(|image| {
        json!({"type": "image", "source": {
            "type": "base64", "media_type": image.media_type, "data": image.data,
        }})
    }));
    json!({"type": "user", "message": {"role": "user", "content": content}})
}

pub(crate) fn interrupt(request_id: &str) -> Value {
    json!({"type": "control_request", "request_id": request_id,
        "request": {"subtype": "interrupt"}})
}

/// Asks the running session for `model` (`claude --model`'s value) from
/// its next message; `None` for the account's default. Checked on Claude
/// Code 2.1.334.
pub(crate) fn set_model(request_id: &str, model: Option<&str>) -> Value {
    let mut request = json!({"subtype": "set_model"});
    if let Some(model) = model {
        request["model"] = json!(model);
    }
    json!({"type": "control_request", "request_id": request_id, "request": request})
}

/// Sets settings of the running session as its command line would: `null`
/// takes one back. Checked on Claude Code 2.1.334 with `effortLevel` and
/// `autoCompactWindow`.
pub(crate) fn apply_settings(request_id: &str, settings: Value) -> Value {
    json!({"type": "control_request", "request_id": request_id,
        "request": {"subtype": "apply_flag_settings", "settings": settings}})
}

/// `2026-12-03T23:00:00.5+02:00` (or `Z`) in ms since the Unix epoch, to
/// the second.
fn rfc3339_ms(t: &str) -> Option<u64> {
    let num = |s: &str| s.parse::<i64>().ok();
    let (date, rest) = t.split_once(['T', 't', ' '])?;
    let mut ymd = date.splitn(3, '-');
    let (y, m, d) = (num(ymd.next()?)?, num(ymd.next()?)?, num(ymd.next()?)?);
    let zone_at = rest.find(['Z', 'z', '+', '-'])?;
    let (clock, zone) = rest.split_at(zone_at);
    let mut hms = clock.splitn(3, ':');
    let (h, mi) = (num(hms.next()?)?, num(hms.next()?)?);
    let sec = num(hms.next()?.split('.').next()?)?;
    let offset = match zone.as_bytes().first()? {
        b'Z' | b'z' => 0,
        sign => {
            let (oh, om) = zone[1..].split_once(':')?;
            let minutes = num(oh)? * 60 + num(om)?;
            if *sign == b'-' { -minutes } else { minutes }
        }
    };
    // Days since 1970-01-01 (Howard Hinnant's days_from_civil).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = days * 86_400 + h * 3600 + mi * 60 + sec - offset * 60;
    u64::try_from(secs).ok()?.checked_mul(1000)
}

/// The live background tasks of `system/background_tasks_changed` (Claude
/// Code 2.1.336) that the person should see: shell commands, subagents and
/// watches, without the CLI's own housekeeping (`ambient`). A command watch
/// comes as `local_bash`: the driver marks it by the agent's `Monitor` call.
fn background(v: &Value) -> Vec<BackgroundTask> {
    v.get("tasks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|t| t.get("ambient").and_then(Value::as_bool) != Some(true))
        .filter_map(|t| {
            let kind = match t.get("task_type").and_then(Value::as_str)? {
                "local_bash" => BackgroundKind::Command,
                "local_agent" | "remote_agent" | "in_process_teammate" => BackgroundKind::Agent,
                "monitor_mcp" | "monitor_ws" => BackgroundKind::Watch,
                _ => return None,
            };
            Some(BackgroundTask {
                id: str_field(t, "task_id")?,
                description: str_field(t, "description").unwrap_or_default(),
                kind,
            })
        })
        .collect()
}

/// Asks for the end of a background command's output (the last 8 KiB).
pub(crate) fn get_task_output(request_id: &str, task: &str) -> Value {
    json!({"type": "control_request", "request_id": request_id,
        "request": {"subtype": "get_task_output", "task_id": task}})
}

/// The answer to [`get_task_output`].
pub(crate) fn task_output(v: &Value) -> Option<BackgroundOutput> {
    Some(BackgroundOutput {
        output: str_field(v, "output")?,
        truncated: v.get("truncated").and_then(Value::as_bool).unwrap_or(false),
    })
}

/// Stops one background task; the session goes on.
pub(crate) fn stop_task(request_id: &str, task: &str) -> Value {
    json!({"type": "control_request", "request_id": request_id,
        "request": {"subtype": "stop_task", "task_id": task}})
}

/// Asks the running session what fills its context, by part (`/context`).
/// `summary` counts from the last answer's usage, without calls to the
/// API. Checked on Claude Code 2.1.335.
pub(crate) fn get_context_usage(request_id: &str) -> Value {
    json!({"type": "control_request", "request_id": request_id,
        "request": {"subtype": "get_context_usage", "detail": "summary"}})
}

/// Asks the running session for its plan's usage windows (`/usage`),
/// without the scan of past transcripts. Checked on Claude Code 2.1.335.
pub(crate) fn get_usage(request_id: &str) -> Value {
    json!({"type": "control_request", "request_id": request_id,
        "request": {"subtype": "get_usage", "skip_behaviors": true}})
}

/// The answer to [`get_context_usage`]: the parts that fill the context,
/// then the compacting buffer and the free room; tool schemas kept out of
/// the context (`deferred`) are left out.
pub(crate) fn context_breakdown(v: &Value) -> Option<ContextBreakdown> {
    let used = v.get("totalTokens").and_then(Value::as_u64)?;
    let window = v.get("maxTokens").and_then(Value::as_u64)?;
    let parts = v
        .get("categories")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let kind = match c.get("kind").and_then(Value::as_str)? {
                "used" => ContextPartKind::Used,
                "buffer" => ContextPartKind::Buffer,
                "free" => ContextPartKind::Free,
                _ => return None,
            };
            Some(ContextPart {
                name: str_field(c, "name")?,
                tokens: c.get("tokens").and_then(Value::as_u64)?,
                kind,
            })
        })
        .filter(|p| p.tokens > 0)
        .collect();
    Some(ContextBreakdown {
        used,
        window,
        parts,
    })
}

/// The plan's windows in the answer to [`get_usage`]; none when the plan
/// has no limits (an API key) or did not say.
pub(crate) fn plan_windows(v: &Value) -> Vec<PlanWindow> {
    let Some(limits) = v.get("rate_limits").filter(|l| l.is_object()) else {
        return Vec::new();
    };
    let window = |name: String, w: &Value| {
        let used = w.get("utilization").and_then(Value::as_f64)?;
        let resets_at_ms = w
            .get("resets_at")
            .and_then(Value::as_str)
            .and_then(rfc3339_ms);
        Some(PlanWindow {
            name,
            // The share, 0 to 100 (the CLI's percentage; above 100 past a cap).
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            used_percent: used.round().clamp(0.0, 100.0) as u32,
            resets_at_ms,
        })
    };
    let fixed = [
        ("five_hour", "5 hours"),
        ("seven_day", "Week"),
        ("seven_day_opus", "Week, Opus"),
        ("seven_day_sonnet", "Week, Sonnet"),
    ];
    let models = limits
        .get("model_scoped")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| window(format!("Week, {}", str_field(m, "display_name")?), m));
    fixed
        .iter()
        .filter_map(|(key, name)| window((*name).to_owned(), limits.get(*key)?))
        .chain(models)
        .collect()
}

pub(crate) fn success(request_id: &str, response: Value) -> Value {
    json!({"type": "control_response", "response": {
        "subtype": "success", "request_id": request_id, "response": response}})
}

pub(crate) fn error(request_id: &str, message: &str) -> Value {
    json!({"type": "control_response", "response": {
        "subtype": "error", "request_id": request_id, "error": message}})
}

/// The answer to an `mcp_message`. A notification needs none, but the CLI
/// waits for every control request, so it gets an empty result.
pub(crate) fn mcp_response(reply: Option<Value>) -> Value {
    let reply = reply.unwrap_or_else(|| json!({"jsonrpc": "2.0", "id": 0, "result": {}}));
    json!({ "mcp_response": reply })
}

pub(crate) fn allow(input: Value) -> Value {
    json!({"behavior": "allow", "updatedInput": input})
}

pub(crate) fn deny(message: &str) -> Value {
    json!({"behavior": "deny", "message": message})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_after_hook_gives_ovras_note_for_the_event_it_answers() {
        let failed = after_tool("PostToolUseFailure", Some("Ovra stopped vim"));
        insta::assert_json_snapshot!(failed, @r#"
        {
          "hookSpecificOutput": {
            "additionalContext": "Ovra stopped vim",
            "hookEventName": "PostToolUseFailure"
          }
        }
        "#);
        assert_eq!(after_tool("PostToolUse", None), json!({}));
    }

    #[test]
    fn images_follow_the_text_as_base64_blocks() {
        let image = AgentImage {
            media_type: "image/png",
            data: "iVBORw0K".into(),
        };
        insta::assert_json_snapshot!(user("look", &[image]));
        assert_eq!(
            user("go", &[]),
            json!({"type": "user", "message": {"role": "user", "content": "go"}})
        );
    }

    #[test]
    fn init_gives_the_passport_and_compact_boundary_its_trigger() {
        let init = r#"{"type":"system","subtype":"init","model":"claude-opus-5-5",
            "claude_code_version":"2.1.331","apiKeySource":"none","mcp_servers":[
            {"name":"ovra","status":"connected"},{"name":"db","status":"failed"},{"status":"x"}]}"#;
        let Incoming::Started { passport, .. } = parse(init) else {
            panic!("not started");
        };
        insta::assert_debug_snapshot!(passport, @r#"
        SessionPassport {
            version: Some(
                "2.1.331",
            ),
            model: Some(
                "claude-opus-5-5",
            ),
            rules: [],
            servers: [
                PassportServer {
                    name: "db",
                    status: "failed",
                },
            ],
            commands: [],
        }
        "#);
        let boundary = |meta: &str| {
            parse(&format!(
                r#"{{"type":"system","subtype":"compact_boundary","compact_metadata":{meta}}}"#
            ))
        };
        assert_eq!(
            boundary(r#"{"trigger":"manual","pre_tokens":151000}"#),
            Incoming::Compacted {
                trigger: CompactTrigger::Manual,
                tokens_before: Some(151_000)
            }
        );
        assert_eq!(
            boundary("null"),
            Incoming::Compacted {
                trigger: CompactTrigger::Auto,
                tokens_before: None
            }
        );
    }

    #[test]
    fn a_turn_says_how_full_its_context_is() {
        let line = r#"{"type":"result","subtype":"success","usage":{"input_tokens":4,
            "iterations":[{"input_tokens":9,"output_tokens":9},{"input_tokens":2,"output_tokens":116,
            "cache_read_input_tokens":21149,"cache_creation_input_tokens":140}]},
            "modelUsage":{"claude-haiku-5-5":{"contextWindow":200000},"claude-opus-5-5":{"contextWindow":1000000}}}"#
            .replace('\n', "");
        let Incoming::TurnEnd { usage, .. } = parse(&line) else {
            panic!("not a turn end");
        };
        assert_eq!(
            (usage.context_tokens, usage.context_window),
            (Some(21_407), Some(1_000_000))
        );
        let Incoming::TurnEnd { usage, .. } =
            parse(r#"{"type":"result","subtype":"success","usage":{"input_tokens":4}}"#)
        else {
            panic!("not a turn end");
        };
        assert_eq!((usage.context_tokens, usage.context_window), (None, None));
    }

    #[test]
    fn the_plans_limit_and_its_reset_are_read() {
        assert_eq!(
            parse(
                r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1795000000}}"#
            ),
            Incoming::RateLimit {
                rejected: true,
                resets_at_ms: Some(1_795_000_000_000)
            }
        );
        assert_eq!(
            parse(r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning"}}"#),
            Incoming::RateLimit {
                rejected: false,
                resets_at_ms: None
            }
        );
        assert_eq!(
            super::limit_reset_in("Claude AI usage limit reached|1795000000"),
            Some(1_795_000_000_000)
        );
        assert_eq!(super::limit_reset_in("a|b"), None);
        assert_eq!(super::limit_reset_in("exit code|1"), None);
    }

    /// As claude 2.1.337 writes it (`emitPermissionDenied`).
    #[test]
    fn a_call_auto_mode_stopped_names_its_tool_use_and_why() {
        let line = r#"{"type":"system","subtype":"permission_denied","tool_name":"Bash",
            "tool_use_id":"toolu_1","decision_reason_type":"classifier",
            "decision_reason_code":"x","decision_reason":"Force push to main",
            "message":"Blocked","uuid":"u","session_id":"s"}"#;
        assert_eq!(
            parse(line),
            Incoming::Denied {
                tool_use_id: "toolu_1".into(),
                classifier: true,
                reason: "Force push to main".into(),
            }
        );
        let rule = r#"{"type":"system","subtype":"permission_denied","tool_use_id":"toolu_2",
            "decision_reason_type":"rule","message":"Denied by a rule"}"#;
        assert_eq!(
            parse(rule),
            Incoming::Denied {
                tool_use_id: "toolu_2".into(),
                classifier: false,
                reason: "Denied by a rule".into(),
            }
        );
    }

    #[test]
    fn lines_that_do_not_matter_are_ignored() {
        for line in [
            "not json",
            "{}",
            r#"{"type":"stream_event","event":{}}"#,
            r#"{"type":"rate_limit_event"}"#,
            r#"{"type":"system","subtype":"permission_denied"}"#,
            r#"{"type":"control_response","response":{}}"#,
        ] {
            assert_eq!(parse(line), Incoming::Ignored, "{line}");
        }
    }

    #[test]
    fn background_work_is_the_whole_live_set_without_the_clis_own() {
        let line = r#"{"type":"system","subtype":"background_tasks_changed","session_id":"x",
            "tasks":[{"task_id":"b1","task_type":"local_bash","description":"Run both test targets"},
            {"task_id":"a1","task_type":"local_agent","description":"Check the docs"},
            {"task_id":"m1","task_type":"post_turn_memory","description":"memory"},
            {"task_id":"w1","task_type":"monitor_ws","description":"Deploy feed"},
            {"task_id":"d1","task_type":"local_bash","description":"x","ambient":true}]}"#;
        let line = line.replace('\n', "");
        let Incoming::Background(tasks) = parse(&line) else {
            panic!("not background work");
        };
        let seen: Vec<_> = tasks
            .iter()
            .map(|t| (t.id.as_str(), t.description.as_str(), t.kind))
            .collect();
        assert_eq!(
            seen,
            [
                ("b1", "Run both test targets", BackgroundKind::Command),
                ("a1", "Check the docs", BackgroundKind::Agent),
                ("w1", "Deploy feed", BackgroundKind::Watch),
            ]
        );
        let empty = r#"{"type":"system","subtype":"background_tasks_changed","tasks":[]}"#;
        assert_eq!(parse(empty), Incoming::Background(Vec::new()));
        let output = task_output(
            &json!({"output": "Test Suite passed", "total_bytes": 9000, "truncated": true}),
        );
        assert_eq!(
            output,
            Some(BackgroundOutput {
                output: "Test Suite passed".into(),
                truncated: true
            })
        );
    }

    #[test]
    fn only_the_sessions_own_text_deltas_are_shown() {
        let delta = |parent: &str, event: &str| {
            parse(&format!(
                r#"{{"type":"stream_event","session_id":"x","parent_tool_use_id":{parent},"event":{event}}}"#
            ))
        };
        let text = r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hel"}}"#;
        let lines = [
            delta("null", text),
            delta(r#""t0""#, text),
            delta("null", r#"{"type":"message_start","message":{}}"#),
            delta(
                "null",
                r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
            ),
            delta(
                "null",
                r#"{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"a"}}"#,
            ),
            delta(
                "null",
                r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hm"}}"#,
            ),
            delta(
                "null",
                r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":""}}"#,
            ),
            delta("null", r#"{"type":"message_stop"}"#),
        ];
        insta::assert_debug_snapshot!(lines, @r#"
        [
            TextDelta(
                "Hel",
            ),
            Ignored,
            Ignored,
            Ignored,
            Ignored,
            Ignored,
            Ignored,
            Ignored,
        ]
        "#);
    }

    #[test]
    fn init_lists_the_commands_a_message_can_start_with() {
        let line = r#"{"type":"system","subtype":"init","session_id":"s2",
            "slash_commands":["clear","/compact","doctor","__hidden","two words","clear",7,"my:cmd"],
            "terminal_slash_commands":["doctor"]}"#;
        let Incoming::Started {
            passport, session, ..
        } = parse(line)
        else {
            panic!("not started");
        };
        assert_eq!(passport.commands, ["clear", "compact", "my:cmd"]);
        assert_eq!(session.as_deref(), Some("s2"));
        let auto = r#"{"type":"system","subtype":"init","permissionMode":"auto"}"#;
        let Incoming::Started {
            permission_mode, ..
        } = parse(auto)
        else {
            panic!("not started");
        };
        assert_eq!(permission_mode.as_deref(), Some("auto"));
        assert_eq!(
            parse(r#"{"type":"conversation_reset","new_conversation_id":"x"}"#),
            Incoming::Cleared
        );
    }

    #[test]
    fn init_lists_the_project_servers_tools() {
        let line = r#"{"type":"system","subtype":"init","tools":["Bash","mcp__ovra__request_review","mcp__docs__search",7]}"#;
        let Incoming::Started { tools, .. } = parse(line) else {
            panic!("not started");
        };
        assert_eq!(tools, ["mcp__docs__search"]);
    }

    #[test]
    fn init_says_who_pays() {
        let init = |extra: &str| {
            parse(&format!(
                r#"{{"type":"system","subtype":"init","session_id":"x"{extra}}}"#
            ))
        };
        let billed = |line: Incoming| match line {
            Incoming::Started { billing, .. } => billing,
            other => panic!("unexpected {other:?}"),
        };
        let plan = r#","apiKeySource":"none","served_by_anthropic":true"#;
        assert_eq!(billed(init(plan)), Some(Billing::Subscription));
        let key = r#","apiKeySource":"ANTHROPIC_API_KEY","served_by_anthropic":true"#;
        assert_eq!(billed(init(key)), Some(Billing::ApiKey));
        assert_eq!(
            billed(init(r#","apiKeySource":"apiKeyHelper""#)),
            Some(Billing::ApiKey)
        );
        let cloud = r#","apiKeySource":"none","served_by_anthropic":false"#;
        assert_eq!(
            billed(init(cloud)),
            Some(Billing::Cloud {
                provider: String::new()
            })
        );
        assert_eq!(billed(init("")), None, "an older CLI says nothing");
    }

    #[test]
    fn a_permission_request_keeps_the_reason_it_asks() {
        let line = r#"{"type":"control_request","request_id":"r7","request":{
            "subtype":"can_use_tool","tool_name":"Bash","input":{"command":"ls"},
            "description":"List files","decision_reason":"This command requires approval",
            "decision_reason_type":"other"}}"#;
        assert_eq!(
            parse(&line.replace('\n', "")),
            Incoming::CanUseTool {
                request_id: "r7".into(),
                tool: "Bash".into(),
                input: json!({"command": "ls"}),
                title: Some("List files".into()),
                reason: Some(PermissionReason {
                    text: "This command requires approval".into(),
                    kind: Some("other".into()),
                }),
            }
        );
    }

    #[test]
    fn the_agents_own_reply_says_where_its_conversation_stands() {
        let own = r#"{"type":"assistant","uuid":"m1","session_id":"c1",
            "message":{"content":[{"type":"text","text":"Done."}]}}"#;
        let Incoming::Messages(_, point) = parse(&own.replace('\n', "")) else {
            panic!("not messages");
        };
        assert_eq!(
            point,
            Some(ResumePoint {
                conversation: "c1".into(),
                message: "m1".into(),
            })
        );
        // A subagent's reply and a tool result are not places to go on from.
        let sub = own.replace(r#""uuid""#, r#""parent_tool_use_id":"t1","uuid""#);
        let result = r#"{"type":"user","uuid":"m2","session_id":"c1","message":{"content":[]}}"#;
        for line in [sub.replace('\n', ""), result.to_owned()] {
            assert!(
                matches!(parse(&line), Incoming::Messages(_, None)),
                "{line}"
            );
        }
    }

    #[test]
    fn tool_results_join_text_blocks() {
        let line = r#"{"type":"user","parent_tool_use_id":"t0","message":{"content":[
            {"type":"tool_result","tool_use_id":"t1","is_error":true,
             "content":[{"type":"text","text":"a"},{"type":"image"}]},
            {"type":"text","text":"subagent prompt"}]}}"#;
        assert_eq!(
            parse(&line.replace('\n', "")),
            Incoming::Messages(
                vec![AgentMessage::ToolResult {
                    tool_use_id: "t1".into(),
                    output: "a\n[image]".into(),
                    is_error: true,
                    parent: Some("t0".into()),
                }],
                None
            )
        );
    }

    #[test]
    fn a_picture_in_a_result_goes_to_the_core_whole() {
        let line = r#"{"type":"user","message":{"content":[
            {"type":"tool_result","tool_use_id":"t1",
             "content":[{"type":"image","source":{"type":"base64","media_type":"image/png","data":"iVBO"}}]}]}}"#;
        assert_eq!(
            parse(&line.replace('\n', "")),
            Incoming::Messages(
                vec![AgentMessage::ToolResult {
                    tool_use_id: "t1".into(),
                    output: format!("{RESULT_IMAGE}iVBO"),
                    is_error: false,
                    parent: None,
                }],
                None
            )
        );
    }

    #[test]
    fn text_that_looks_like_a_picture_line_stays_text() {
        let fake = format!("{RESULT_IMAGE}iVBO");
        let line = json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": "t1", "content": fake},
            {"type": "tool_result", "tool_use_id": "t2", "content": [{"type": "text", "text": fake}]},
        ]}});
        let Incoming::Messages(messages, _) = parse(&line.to_string()) else {
            panic!("not messages");
        };
        for message in messages {
            let AgentMessage::ToolResult { output, .. } = message else {
                panic!("not a result");
            };
            assert_eq!(output, "[image]iVBO");
        }
    }

    #[test]
    fn a_failed_result_carries_its_reason() {
        let line = r#"{"type":"result","subtype":"error_max_budget_usd","is_error":true,
            "total_cost_usd":0.0123456,"usage":{"input_tokens":3,"cache_read_input_tokens":10,
            "output_tokens":7}}"#;
        assert_eq!(
            parse(&line.replace('\n', "")),
            Incoming::TurnEnd {
                usage: TurnUsage {
                    input_tokens: 13,
                    output_tokens: 7,
                    cost_micro_usd: Some(12346),
                    ..TurnUsage::default()
                },
                interrupted: false,
                error: Some("The turn stopped: it reached its budget.".into()),
            }
        );
    }

    #[test]
    fn a_turn_counts_its_subagents_tokens_and_how_long_it_ran() {
        // The main loop read 10 and wrote 2; a Haiku subagent spent 105 more.
        let line = r#"{"type":"result","subtype":"success","duration_ms":4608,
            "usage":{"input_tokens":4,"cache_read_input_tokens":6,"output_tokens":2},
            "model_usage_since_last_result":{
            "claude-opus-5-5":{"inputTokens":4,"cacheReadInputTokens":6,"outputTokens":2},
            "claude-haiku-5-5":{"inputTokens":50,"cacheCreationInputTokens":40,"outputTokens":15}}}"#;
        let Incoming::TurnEnd { usage, .. } = parse(&line.replace('\n', "")) else {
            panic!("not a turn end");
        };
        assert_eq!((usage.helper_tokens, usage.busy_ms), (105, 4608));
        // An older CLI says neither.
        let Incoming::TurnEnd { usage, .. } =
            parse(r#"{"type":"result","subtype":"success","usage":{"input_tokens":4}}"#)
        else {
            panic!("not a turn end");
        };
        assert_eq!((usage.helper_tokens, usage.busy_ms), (0, 0));
    }

    #[test]
    fn an_interrupted_turn_is_no_failure() {
        // The `result` of Claude Code 2.1.331 after an interrupt during a tool call.
        let line = r#"{"type":"result","subtype":"error_during_execution","is_error":true,
            "terminal_reason":"aborted_tools","usage":{"input_tokens":2,"output_tokens":5}}"#;
        assert_eq!(
            parse(&line.replace('\n', "")),
            Incoming::TurnEnd {
                usage: TurnUsage {
                    input_tokens: 2,
                    output_tokens: 5,
                    cost_micro_usd: None,
                    ..TurnUsage::default()
                },
                interrupted: true,
                error: None,
            }
        );
    }

    #[test]
    fn the_context_breakdown_keeps_what_fills_it_and_the_room_left() {
        // Claude Code 2.1.335's answer to `get_context_usage` (summary), cut.
        let answer = json!({"categories": [
            {"id": "system_prompt", "name": "System prompt", "tokens": 10538, "color": "promptBorder", "kind": "used"},
            {"id": "system_tools_deferred", "name": "System tools (deferred)", "tokens": 23421, "isDeferred": true, "kind": "deferred"},
            {"id": "skills", "name": "Skills", "tokens": 8946, "kind": "used"},
            {"id": "messages", "name": "Messages", "tokens": 0, "kind": "used"},
            {"id": "autocompact_buffer", "name": "Autocompact buffer", "tokens": 33000, "kind": "buffer"},
            {"id": "free_space", "name": "Free space", "tokens": 431568, "kind": "free"}],
            "totalTokens": 19484, "maxTokens": 500000, "percentage": 4});
        let part = |name: &str, tokens, kind| ContextPart {
            name: name.into(),
            tokens,
            kind,
        };
        assert_eq!(
            context_breakdown(&answer),
            Some(ContextBreakdown {
                used: 19484,
                window: 500_000,
                parts: vec![
                    part("System prompt", 10538, ContextPartKind::Used),
                    part("Skills", 8946, ContextPartKind::Used),
                    part("Autocompact buffer", 33000, ContextPartKind::Buffer),
                    part("Free space", 431_568, ContextPartKind::Free),
                ],
            })
        );
        assert_eq!(context_breakdown(&json!({})), None);
    }

    #[test]
    fn plan_windows_say_how_much_is_used_and_when_it_resets() {
        let answer = json!({"subscription_type": "max", "rate_limits_available": true,
            "rate_limits": {
                "five_hour": {"utilization": 86.4, "resets_at": "2026-12-03T18:40:00.123+00:00"},
                "seven_day": {"utilization": 41, "resets_at": "2026-12-08T09:00:00+02:00"},
                "seven_day_opus": null,
                "model_scoped": [{"display_name": "Fable", "utilization": 12, "resets_at": null}]}});
        let window = |name: &str, used_percent, resets_at_ms| PlanWindow {
            name: name.into(),
            used_percent,
            resets_at_ms,
        };
        assert_eq!(
            plan_windows(&answer),
            vec![
                window("5 hours", 86, Some(1_796_323_200_000)),
                window("Week", 41, Some(1_796_713_200_000)),
                window("Week, Fable", 12, None),
            ]
        );
        // An API key: no plan windows.
        let none = json!({"rate_limits_available": false, "rate_limits": null});
        assert_eq!(plan_windows(&none), Vec::new());
    }
}
