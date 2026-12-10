//! One session's conversation with a `claude` process over stream-json,
//! independent of how the process was started, so tests drive it through
//! in-memory pipes.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use ovra_core::protocol::agents::{
    AgentMessage, AgentStatus, Billing, ResumePoint, SessionPassport,
};
use ovra_core::protocol::levels::{
    AgentContext, AgentEffort, COMPACT_EARLY_TOKENS, Level, model_arg,
};
use ovra_core::protocol::permissions::{Decision, PermissionReason};
use ovra_core::services::{AgentHost, AgentImage, BeforeTool, ToolRole};
use serde_json::Value;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::policy;
use crate::wire::{self, Incoming};

/// How long a stopped session may take to exit before it is killed.
pub(crate) const STOP_GRACE: Duration = Duration::from_secs(5);

/// What the core asks of a running session.
#[derive(Debug)]
pub(crate) enum Command {
    Send(String, Vec<AgentImage>),
    Interrupt,
    /// The model, effort and context from the next message on.
    Level(Level),
    /// Asks the CLI something and passes on its answer.
    Ask(Ask, oneshot::Sender<Result<Value, String>>),
    /// Stops one background task.
    StopTask(String),
    /// Interrupts the turn and closes stdin, which ends the process.
    Stop,
}

/// What [`Command::Ask`] asks.
#[derive(Debug, Clone)]
pub(crate) enum Ask {
    /// What fills the context, by part.
    Context,
    /// The plan's usage windows.
    Plan,
    /// The end of a background command's output.
    TaskOutput(String),
}

/// How the conversation ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Ended {
    /// The process closed stdout. `stopped` if the core asked it to stop.
    Closed { stopped: bool },
    /// The process did not close stdout within [`STOP_GRACE`] of a stop.
    Unresponsive,
    /// The session failed in a way the process cannot recover from.
    Failed(String),
}

/// Writes JSON lines to stdin until the channel closes, then closes stdin.
async fn write_lines(
    mut stdin: impl AsyncWrite + Unpin,
    mut lines: mpsc::UnboundedReceiver<Value>,
) {
    while let Some(line) = lines.recv().await {
        let mut bytes = line.to_string().into_bytes();
        bytes.push(b'\n');
        if stdin.write_all(&bytes).await.is_err() || stdin.flush().await.is_err() {
            return;
        }
    }
    let _ = stdin.shutdown().await;
}

/// One turn's cost from the session's totals before and after it. A total
/// below the one before means the CLI started counting again (`/clear`):
/// all of it is this turn's.
fn turn_cost(before: u64, total: u64) -> u64 {
    if total < before {
        total
    } else {
        total - before
    }
}

struct Driver {
    cwd: PathBuf,
    host: AgentHost,
    /// The session's IDE tools role; `None` passes no `ovra` MCP server.
    ide: Option<ToolRole>,
    out: Option<mpsc::UnboundedSender<Value>>,
    /// Messages held back until the CLI has answered `initialize`.
    queued: Option<Vec<(String, Vec<AgentImage>)>>,
    /// Permission requests waiting for a person, by control request id.
    asking: HashMap<String, JoinHandle<()>>,
    interrupts: u32,
    /// Level changes asked for, for their request ids.
    levels: u32,
    /// Questions to the CLI waiting for its answer, by request id.
    questions: HashMap<String, oneshot::Sender<Result<Value, String>>>,
    asked: u32,
    stopping: bool,
    /// The session's cost so far: `result.total_cost_usd` counts the whole
    /// session, `TurnEnd` one turn.
    cost_micro_usd: u64,
    /// The rule files found when the process started, for the passport.
    rules: Vec<String>,
    /// The passport last recorded: `init` comes with every turn, the
    /// transcript gets it only when it changes.
    passport: Option<SessionPassport>,
    /// A new conversation started (`/clear`): the next `init` names its id.
    cleared: bool,
    /// Where the conversation stands after the agent's latest reply, for
    /// the turn's end (`docs/specs/rewind.md`).
    point: Option<ResumePoint>,
    /// When the plan's usage limit resets, while the CLI says it is
    /// reached (`rate_limit_event`): a failed turn then waits for it.
    limit_resets_ms: Option<u64>,
    /// Where the commands the core says to contain run.
    contain: Option<crate::contain::Container>,
    servers: crate::relay::Servers,
    /// Screens being read; stopped before the servers close.
    screens: tokio::task::JoinSet<()>,
    /// The calls whose command runs in the sandbox, by tool use id, until
    /// they end: what the sandbox kept them out of is asked for then.
    contained: crate::crossing::Contained,
    /// The subagents it started: the only sessions `SendMessage` reaches.
    peers: crate::peers::Peers,
    /// Its `Monitor` calls: which background tasks only wait.
    watches: crate::watches::Watches,
    /// The CLI said it runs in Claude's auto mode: a call the core leaves
    /// to it is its classifier's to decide (ADR 0032, amendment
    /// 2026-12-08), with no rule of the hook's own on top.
    auto_mode: bool,
}

/// Who the conversation is for: the session's folder, its host, its IDE
/// tools role (`None` passes no `ovra` MCP server) and the rule files found
/// at its start.
pub(crate) struct Session {
    pub(crate) cwd: PathBuf,
    pub(crate) host: AgentHost,
    pub(crate) ide: Option<ToolRole>,
    pub(crate) rules: Vec<String>,
    /// Where its commands run when the core says to contain them.
    pub(crate) contain: Option<crate::contain::Container>,
    /// The project's stdio servers Ovra started for it (ADR 0041).
    pub(crate) servers: crate::relay::Servers,
}

impl Driver {
    fn write(&self, line: Value) {
        if let Some(out) = &self.out {
            let _ = out.send(line);
        }
    }

    fn send(&mut self, text: String, images: Vec<AgentImage>) {
        match &mut self.queued {
            Some(queued) => queued.push((text, images)),
            None => self.write(wire::user(&text, &images)),
        }
    }

    fn interrupt(&mut self) {
        self.interrupts += 1;
        self.write(wire::interrupt(&format!("interrupt{}", self.interrupts)));
    }

    /// Asks for `level` (`docs/specs/model-effort.md`): the model, effort
    /// and compacting window, each set back to the account's when `level`
    /// leaves it to the account.
    fn level(&mut self, level: Level) {
        self.levels += 1;
        let model = level.model.map(|m| model_arg(m, level.context));
        let id = format!("level{}", self.levels);
        self.write(wire::set_model(&format!("{id}-model"), model.as_deref()));
        let window = (level.context == AgentContext::CompactEarly).then_some(COMPACT_EARLY_TOKENS);
        let settings = serde_json::json!({
            "effortLevel": level.effort.map(AgentEffort::word),
            "autoCompactWindow": window,
        });
        self.write(wire::apply_settings(&format!("{id}-settings"), settings));
    }

    fn command(&mut self, command: Option<Command>) {
        match command {
            Some(Command::Send(text, images)) => self.send(text, images),
            Some(Command::Interrupt) => self.interrupt(),
            Some(Command::Level(level)) => self.level(level),
            Some(Command::Ask(ask, answer)) => {
                self.asked += 1;
                let id = format!("ask{}", self.asked);
                self.write(match ask {
                    Ask::Context => wire::get_context_usage(&id),
                    Ask::Plan => wire::get_usage(&id),
                    Ask::TaskOutput(task) => wire::get_task_output(&id, &task),
                });
                self.questions.insert(id, answer);
            }
            Some(Command::StopTask(task)) => {
                self.asked += 1;
                self.write(wire::stop_task(&format!("stop{}", self.asked), &task));
            }
            // A dropped handle means the core forgot the session.
            Some(Command::Stop) | None => {
                if !self.stopping {
                    self.stopping = true;
                    self.interrupt();
                    // Answer tasks hold writers too; stdin closes once all are gone.
                    for (_, task) in self.asking.drain() {
                        task.abort();
                    }
                    self.out = None;
                }
            }
        }
    }

    /// Handles one stdout line; `Err` ends the session.
    async fn line(&mut self, line: &str) -> Result<(), String> {
        match wire::parse(line) {
            Incoming::Started {
                billing,
                tools,
                mut passport,
                session,
                permission_mode,
            } => {
                // Auto leaves calls to Claude's classifier only once the
                // agent says it runs in auto mode (ADR 0032).
                if let Some(mode) = permission_mode {
                    self.auto_mode = mode == "auto";
                    self.host.auto_mode(self.auto_mode);
                }
                // A resume continues the new conversation, not the cleared one.
                if self.cleared
                    && let Some(id) = session
                {
                    self.cleared = false;
                    self.host.agent_session(id);
                }
                if let Some(billing) = billing {
                    self.host.billing(with_provider(billing));
                }
                if !tools.is_empty() {
                    self.host.server_tools(&tools);
                }
                passport.rules.clone_from(&self.rules);
                if self.passport.as_ref() != Some(&passport) {
                    self.passport = Some(passport.clone());
                    self.host.message(AgentMessage::Started { passport });
                }
                self.host.status(AgentStatus::Working);
            }
            Incoming::Messages(messages, point) => {
                if point.is_some() {
                    self.point = point;
                }
                let results = messages
                    .iter()
                    .any(|m| matches!(m, AgentMessage::ToolResult { .. }));
                for message in messages {
                    self.watches.note(&message);
                    self.host.message(message);
                }
                if results {
                    // A direct session snapshots the tree as the tool ends.
                    self.host.tools_settled().await;
                }
            }
            Incoming::TextDelta(text) => self.host.text_delta(text),
            Incoming::Background(tasks) => self.host.background(self.watches.mark(tasks)),
            Incoming::RateLimit {
                rejected,
                resets_at_ms,
            } => self.limit_resets_ms = resets_at_ms.filter(|_| rejected),
            Incoming::Compacted {
                trigger,
                tokens_before,
            } => self.host.message(AgentMessage::Compacted {
                trigger,
                tokens_before,
            }),
            // Claude's auto mode stopped a call: the core may ask the
            // person to run it once (ADR 0032).
            Incoming::Denied {
                tool_use_id,
                classifier: true,
                reason,
            } => self.host.blocked(&tool_use_id, reason),
            Incoming::Denied { .. } => {}
            Incoming::Cleared => {
                self.cleared = true;
                self.point = None;
                self.host.message(AgentMessage::Cleared);
            }
            Incoming::TurnEnd {
                mut usage,
                interrupted,
                error,
            } => {
                self.contained.clear();
                if let Some(total) = usage.cost_micro_usd {
                    usage.cost_micro_usd = Some(turn_cost(self.cost_micro_usd, total));
                    self.cost_micro_usd = total;
                }
                if interrupted {
                    self.host.message(AgentMessage::Interrupted);
                }
                if let Some(message) = error {
                    let resets = self
                        .limit_resets_ms
                        .or_else(|| wire::limit_reset_in(&message));
                    self.host.message(match resets {
                        Some(resets_at_ms) => AgentMessage::PlanLimit {
                            resets_at_ms,
                            message,
                        },
                        None => AgentMessage::Error { message },
                    });
                }
                self.host
                    .message(AgentMessage::TurnEnd { usage, point: None });
                self.host.status(AgentStatus::Idle);
            }
            Incoming::CanUseTool {
                request_id,
                tool,
                input,
                title,
                reason,
            } => self.ask(request_id, tool, input, title, reason),
            Incoming::Hook {
                request_id,
                callback_id,
                input,
            } => {
                let line = if callback_id == wire::POLICY_HOOK {
                    // The CLI waits for the hook, so the tool has not run yet:
                    // a direct session snapshots the tree first (ADR 0005).
                    // Other Claude sessions are out of reach before
                    // anything else is asked.
                    let verdict = match self.peers.verdict(&input) {
                        Some(refused) => refused,
                        None => match self.before_tool(&input).await {
                            BeforeTool::Deny(reason) => policy::Verdict::Deny(reason),
                            BeforeTool::Ask(reason) => policy::Verdict::Ask(reason),
                            // The core checked Ovra's data, other tasks'
                            // copies and folder rules already; the rest
                            // is the classifier's, as in Claude Code alone.
                            BeforeTool::Proceed if self.auto_mode => policy::Verdict::Pass,
                            BeforeTool::Proceed => policy::pre_tool_use(&self.cwd, &input),
                            // Never run as the session does: without a
                            // container, the command is refused.
                            BeforeTool::Contain(grants) => {
                                self.contained.started(&input);
                                crate::contain::verdict(self.contain.as_ref(), &input, &grants)
                            }
                        },
                    };
                    wire::success(&request_id, verdict.to_hook_output())
                } else if callback_id == wire::AFTER_HOOK {
                    let event = input
                        .get("hook_event_name")
                        .and_then(Value::as_str)
                        .unwrap_or("PostToolUse");
                    self.peers.after(&input);
                    if event == "PostToolUse" {
                        self.screen(&input);
                    }
                    let crossing = self.crossing(&input);
                    let note = match (self.host.after_tool(), crossing) {
                        (Some(a), Some(b)) => Some(format!("{a}\n{b}")),
                        (a, b) => a.or(b),
                    };
                    wire::success(&request_id, wire::after_tool(event, note.as_deref()))
                } else {
                    wire::error(&request_id, &format!("unknown hook {callback_id}"))
                };
                self.write(line);
            }
            Incoming::Mcp {
                request_id,
                server,
                message,
            } => self.mcp(request_id, &server, message),
            Incoming::UnknownControl {
                request_id,
                subtype,
            } => self.write(wire::error(
                &request_id,
                &format!("Ovra does not support {subtype}"),
            )),
            Incoming::ControlResponse {
                request_id, error, ..
            } if request_id == wire::INIT_ID => {
                if let Some(error) = error {
                    return Err(format!("claude did not start the session: {error}"));
                }
                for (text, images) in self.queued.take().unwrap_or_default() {
                    self.write(wire::user(&text, &images));
                }
            }
            Incoming::Cancel { request_id } => {
                // Waiting until the task is gone withdraws the request from
                // the core before any later line is handled.
                if let Some(task) = self.asking.remove(&request_id) {
                    task.abort();
                    let _ = task.await;
                }
            }
            // A level the session refused (a long context the account does
            // not have): the session keeps running as it was.
            Incoming::ControlResponse {
                request_id,
                error,
                response,
            } if self.questions.contains_key(&request_id) => {
                if let Some(answer) = self.questions.remove(&request_id) {
                    let _ = answer.send(error.map_or(Ok(response), Err));
                }
            }
            Incoming::ControlResponse {
                request_id,
                error: Some(error),
                ..
            } if request_id.starts_with("level") => {
                tracing::warn!(%request_id, %error, "claude refused a model or effort change");
            }
            Incoming::ControlResponse { .. } | Incoming::Ignored => {}
        }
        Ok(())
    }

    /// Passes a message for the `ovra` MCP server to the core's IDE tools.
    /// A tool call can wait on the core (starting a worker), so it runs on
    /// its own while the conversation goes on.
    fn mcp(&mut self, request_id: String, server: &str, message: Value) {
        // An extension's tools (ADR 0031): the core checks that the
        // session got that server.
        if server.starts_with(ovra_core::ext::EXT_SERVER_PREFIX) {
            let Some(out) = self.out.clone() else {
                return;
            };
            let (host, server) = (self.host.clone(), server.to_owned());
            tokio::spawn(async move {
                let reply = host.call_ext(&server, message).await;
                let _ = out.send(wire::success(&request_id, wire::mcp_response(reply)));
            });
            return;
        }
        if let Some(relay) = self.servers.get(server).cloned() {
            let Some(out) = self.out.clone() else {
                return;
            };
            tokio::spawn(async move {
                let reply = relay.answer_claude(message).await;
                let _ = out.send(wire::success(&request_id, wire::mcp_response(reply)));
            });
            return;
        }
        let Some(role) = self.ide.filter(|_| server == wire::IDE_SERVER) else {
            self.write(wire::error(
                &request_id,
                &format!("Ovra has no MCP server {server} for this session"),
            ));
            return;
        };
        let Some(out) = self.out.clone() else {
            return;
        };
        let host = self.host.clone();
        tokio::spawn(async move {
            let reply = host.call_ide(role, message).await;
            let _ = out.send(wire::success(&request_id, wire::mcp_response(reply)));
        });
    }

    /// A relayed server's tool with a screen finished (`hook` is the
    /// `PostToolUse` input): its page is read and the core shows it under
    /// the call, matched by the call's id (`docs/specs/mcp-apps.md`).
    fn screen(&mut self, hook: &Value) {
        let Some(name) = hook.get("tool_name").and_then(Value::as_str) else {
            return;
        };
        let input = hook
            .get("tool_input")
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        // Only one server's kept call may match: else none is shown.
        let mut found = self
            .servers
            .named(name)
            .into_iter()
            .filter_map(|(server, relay, tool)| {
                Some((server, relay, relay.take_finished(&tool, &input)?))
            })
            .collect::<Vec<_>>();
        if found.len() != 1 {
            return;
        }
        let Some((server, relay, finished)) = found.pop() else {
            return;
        };
        let tool_use_id = hook
            .get("tool_use_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let (host, relay, server) = (self.host.clone(), relay.clone(), server.to_owned());
        while self.screens.try_join_next().is_some() {}
        self.screens.spawn(async move {
            match relay.page(&finished).await {
                Ok((html, meta)) => {
                    let shown = ovra_core::services::ShownScreen {
                        server,
                        tool: finished.tool,
                        tool_use_id,
                        input: finished.input,
                        result: finished.result,
                        html,
                        meta,
                        connection: std::sync::Arc::new(relay),
                    };
                    host.screen_shown(shown).await;
                }
                Err(why) => tracing::debug!(%server, %why, "no screen for a tool call"),
            }
        });
    }

    /// What the agent hears of the folders the sandbox kept the contained
    /// call that `hook`, an after-hook input, reports out of.
    fn crossing(&mut self, hook: &Value) -> Option<String> {
        let within = self.contain.as_ref()?.boundary();
        let wanted = self.contained.ended(hook, &within)?;
        self.host.after_contained(wanted)
    }

    /// What the core says about the call a `PreToolUse` hook input names
    /// (`tool_use_id`, `tool_name`, `tool_input`). Without a tool name
    /// there is nothing to decide.
    async fn before_tool(&self, hook: &Value) -> BeforeTool {
        let Some(name) = hook.get("tool_name").and_then(Value::as_str) else {
            return BeforeTool::Proceed;
        };
        let input = hook.get("tool_input").cloned().unwrap_or(Value::Null);
        let id = hook.get("tool_use_id").and_then(Value::as_str);
        self.host
            .before_tool(id, &crate::tools::tool(name, input))
            .await
    }

    /// Asks the person through the core and answers the CLI when they do.
    fn ask(
        &mut self,
        request_id: String,
        tool: String,
        input: Value,
        title: Option<String>,
        reason: Option<PermissionReason>,
    ) {
        let Some(out) = self.out.clone() else {
            return;
        };
        let host = self.host.clone();
        self.asking.retain(|_, task| !task.is_finished());
        let id = request_id.clone();
        let task = tokio::spawn(async move {
            let request = crate::tools::tool(&tool, input.clone());
            let answer = host.ask(request, title, reason).await;
            let response = match answer.decision {
                Decision::Allow => wire::allow(input),
                Decision::Deny => wire::deny(
                    answer
                        .message
                        .as_deref()
                        .unwrap_or("The person denied this tool call."),
                ),
            };
            let _ = out.send(wire::success(&id, response));
        });
        self.asking.insert(request_id, task);
    }
}

/// Talks to the process until it closes stdout or ignores a stop. `prompt`
/// is the first message, with its images.
pub(crate) async fn run(
    stdout: impl AsyncBufRead + Unpin,
    stdin: impl AsyncWrite + Unpin + Send + 'static,
    session: Session,
    prompt: (String, Vec<AgentImage>),
    mut commands: mpsc::UnboundedReceiver<Command>,
) -> Ended {
    let (out, lines) = mpsc::unbounded_channel();
    tokio::spawn(write_lines(stdin, lines));
    let Session {
        cwd,
        host,
        ide,
        rules,
        contain,
        servers,
    } = session;
    let mut driver = Driver {
        cwd,
        host,
        ide,
        out: Some(out),
        queued: Some(vec![prompt]),
        asking: HashMap::new(),
        interrupts: 0,
        levels: 0,
        questions: HashMap::new(),
        asked: 0,
        stopping: false,
        cost_micro_usd: 0,
        rules,
        contain,
        servers,
        screens: tokio::task::JoinSet::new(),
        contained: Default::default(),
        auto_mode: false,
        peers: Default::default(),
        watches: Default::default(),
        passport: None,
        cleared: false,
        point: None,
        limit_resets_ms: None,
    };
    driver.write(wire::initialize());
    let mut stdout = stdout.lines();
    let mut deadline = None;
    let ended = loop {
        let grace = async {
            match deadline {
                Some(at) => tokio::time::sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            line = stdout.next_line() => match line {
                Ok(Some(line)) => {
                    if let Err(message) = driver.line(&line).await {
                        break Ended::Failed(message);
                    }
                }
                Ok(None) | Err(_) => break Ended::Closed { stopped: driver.stopping },
            },
            command = commands.recv(), if !driver.stopping => {
                driver.command(command);
                if driver.stopping {
                    deadline = Some(tokio::time::Instant::now() + STOP_GRACE);
                }
            }
            () = grace => break Ended::Unresponsive,
        }
    };
    for (_, task) in driver.asking.drain() {
        task.abort();
    }
    // A screen read late is not shown after its servers closed.
    driver.screens.abort_all();
    while driver.screens.join_next().await.is_some() {}
    if !driver.servers.is_empty() {
        // The servers stop with the session: their screens close.
        driver.host.servers_closed();
    }
    ended
}

/// Names the cloud provider from the variables Claude Code reads to choose
/// one; `init` does not say which.
fn with_provider(billing: Billing) -> Billing {
    match billing {
        Billing::Cloud { provider } if provider.is_empty() => {
            let set =
                |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty() && v != "0");
            let provider = [
                ("CLAUDE_CODE_USE_BEDROCK", "bedrock"),
                ("CLAUDE_CODE_USE_VERTEX", "vertex"),
                ("CLAUDE_CODE_USE_FOUNDRY", "foundry"),
            ]
            .into_iter()
            .find(|(name, _)| set(name))
            .map(|(_, provider)| provider.to_owned())
            .unwrap_or_default();
            Billing::Cloud { provider }
        }
        other => other,
    }
}

#[cfg(test)]
mod cost_tests {
    use super::turn_cost;

    #[test]
    fn a_turn_costs_the_growth_of_the_total_and_a_reset_total_counts_whole() {
        assert_eq!(turn_cost(0, 2_000), 2_000);
        assert_eq!(turn_cost(2_000, 2_500), 500);
        // After `/clear` the CLI counts from zero.
        assert_eq!(turn_cost(2_500, 1_000), 1_000);
    }
}
