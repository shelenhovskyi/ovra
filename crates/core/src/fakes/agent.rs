//! [`ScriptedAgent`]: an agent runtime that plays a script.

#[allow(clippy::wildcard_imports)]
use super::*;
use crate::protocol::agents::{
    AgentMessage, AgentStatus, ContextBreakdown, PlanWindow, ProjectAgentConfig, ResumePoint,
    SandboxReport, SessionId, TurnUsage,
};
use crate::protocol::catalog::Plugin;
use crate::protocol::levels::Level;
use crate::protocol::permissions::Decision;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{
    AgentHost, AgentImage, AgentRuntime, AgentSpec, BeforeTool, BoxFuture, CommandLine, Result,
    ResumeCommand, RunningAgent, ToolRole,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// One step of a [`ScriptedAgent`] turn.
#[derive(Debug, Clone)]
pub enum Step {
    /// Writes assistant text.
    Say(&'static str),
    /// Writes assistant text a few words at a time, then the whole message,
    /// as an agent that streams its text does.
    Stream(&'static str),
    /// Starts writing assistant text a few words at a time and is still
    /// writing it when the turn is interrupted or the session stopped, so
    /// a front end can see text that streams in.
    Partial(&'static str),
    /// Asks to use a tool. If allowed, reports a successful result; if
    /// denied, an error result with the denial message. An allowed call of
    /// one of Ovra's tools (`mcp__ovra__<name>`, input = its arguments) goes
    /// to the IDE tools and reports their answer; an allowed `Write`
    /// (`file_path` relative to the session's folder, `content`) goes to
    /// the [`ScriptedAgent::writes_files`] writer, if any.
    Use {
        tool: &'static str,
        input: serde_json::Value,
    },
    /// Fails the session.
    Fail(&'static str),
    /// Goes on after this many milliseconds (of paused time in a test).
    Wait(u64),
    /// Marks this name done in the agent's [`Signals`].
    Signal(&'static str),
    /// Goes on once a session sharing the agent's [`Signals`] ran
    /// `Signal` with this name (at once if one did already).
    Until(&'static str),
    /// Reports what runs in the background from now on: one command per
    /// entry, its text both id and description; empty when nothing does.
    /// `stop_background` takes one out; its output is `output of <id>`.
    /// An entry starting `watch:` is a watch, not a command.
    Background(&'static [&'static str]),
}

/// An agent that plays a script: turn 0 on start, turn N on the N-th
/// message; a worker answers a message that is only a note from Ovra with
/// an empty turn instead. After the last turn it waits idle. It reports `scripted-<id>` as
/// its own session id, or keeps the one it resumes. An interrupt skips the rest of
/// the turn. Needs a Tokio runtime.
#[derive(Default)]
pub struct ScriptedAgent {
    turns: Vec<Vec<Step>>,
    /// Scripts for sessions with IDE tools of a role, instead of `turns`.
    roles: Vec<(ToolRole, Vec<Vec<Step>>)>,
    writer: Option<Arc<Writer>>,
    signals: Signals,
    hooks: bool,
    /// Every spec it was started with.
    pub started: Mutex<Vec<AgentSpec>>,
    /// Set, each turn's end says where the conversation stands
    /// (`<own id>#<n>`, the process's n-th turn), and a branch at a reply
    /// (`resume_at`) reports `<resumed>@<reply>` as its own id.
    pub points: AtomicBool,
    /// Every side question's spec, in order; each is answered
    /// `Aside: <question>`...
    pub asides: Mutex<Vec<AgentSpec>>,
    /// ...once this is notified, if set.
    pub aside_gate: Mutex<Option<Arc<tokio::sync::Notify>>>,
    /// The Coordinator's turns (`converse`) answer once this is notified, if set.
    pub converse_gate: Mutex<Option<Arc<tokio::sync::Notify>>>,
    /// The Coordinator's look after a report (`answer_once` without a
    /// `<message>`) answers once this is notified, if set.
    pub follow_gate: Mutex<Option<Arc<tokio::sync::Notify>>>,
    /// A tool call each kept-conversation answer runs before it writes,
    /// told to its `partial` first.
    pub converse_doing: Mutex<Option<crate::protocol::agents::Activity>>,
    /// What `ask_once` answers; `None` refuses, as a runtime that cannot.
    pub once: Mutex<Option<String>>,
    /// Every `ask_once` spec, in order.
    pub asked_once: Mutex<Vec<AgentSpec>>,
    /// Every `answer_once` spec, in order. A message (the text inside
    /// `<message>` marks) that ends with `?` is answered `Answer: <message>`
    /// and the facts' git line if it names a branch; one that starts with
    /// "Also" goes to the last task the facts label (`TASK Tn`); one that
    /// starts with "Remember " keeps the rest (`REMEMBER preference: ...`)
    /// under a short reply; one that
    /// starts with "Resume" goes on with every stopped or failed line the
    /// facts label (`RESUME T1 A1 A3`); one that starts with a word in
    /// brackets (`[TASK A2] ...`) answers that word; any other asks for a
    /// task. The Coordinator's look after a report (no `<message>`) goes
    /// on with every failed line when the person's last line says "Take it
    /// on", writes a note for "Keep me posted", and is quiet otherwise.
    pub answered_once: Mutex<Vec<AgentSpec>>,
    /// Set, `answer_once` fails with it.
    pub answer_error: Mutex<Option<String>>,
    /// `converse` (the Coordinator's kept conversation): the conversation
    /// each turn went on with (`None` for a new one), in order.
    pub conversed: Mutex<Vec<Option<String>>>,
    /// The context each `converse` turn says it read; 1000 when unset.
    pub context_tokens: Mutex<Option<u64>>,
    /// Set, `converse` fails with it when it goes on with a conversation.
    pub resume_error: Mutex<Option<String>>,
    /// How much of the plan's five-hour window running sessions say is
    /// used (`plan_usage`); 42 when unset.
    pub plan_used: Arc<Mutex<Option<u32>>>,
    /// The images sent with messages after a start, in order.
    pub images: Arc<Mutex<Vec<AgentImage>>>,
    /// Every level a running session was asked for, in order.
    pub levels: Arc<Mutex<Vec<Level>>>,
    /// What `project_config` reports for every project...
    pub config: Mutex<ProjectAgentConfig>,
    /// ...except for these folders.
    pub configs: Mutex<BTreeMap<PathBuf, ProjectAgentConfig>>,
    /// The sandbox it reports after each spawn (`None`: without one).
    pub sandbox: Mutex<Option<SandboxReport>>,
    /// The other accounts' folders it finds (`AgentRuntime::config_dirs`).
    pub config_dirs: Mutex<Vec<PathBuf>>,
    /// The conversations it finds in every folder, as kept, newest first
    /// (`AgentRuntime::conversations`).
    pub conversations: Mutex<Vec<crate::protocol::agents::TerminalConversation>>,
    /// Every `resume_command` asked, in order; each answers
    /// `claude --resume <id>` in its folder.
    pub resume_commands: Mutex<Vec<ResumeCommand>>,
    /// The plugins it finds installed, for every account.
    pub plugins: Mutex<Vec<Plugin>>,
    /// The person's own MCP servers it finds, for every account and project.
    pub own_servers: Mutex<Vec<crate::services::OwnServer>>,
    /// The account folder each `own_servers` call named, in order.
    pub own_servers_asked: Mutex<Vec<Option<PathBuf>>>,
    /// What its marketplaces offer (`AgentRuntime::market`).
    pub market: Mutex<crate::services::MarketListing>,
    /// Every plugin installed and marketplace added, in order:
    /// `install <id>`, `add <source>`.
    pub plugin_calls: Mutex<Vec<String>>,
    /// The account folder it names (`AgentRuntime::account_dir`), for
    /// every account; `None`: none.
    pub account: Mutex<Option<PathBuf>>,
    /// The provider it stands in for; `None`: Claude, able to do everything.
    provider: Option<crate::protocol::agents::ProviderInfo>,
    /// Providers it also stands in for, after the first.
    also: Vec<crate::protocol::agents::ProviderInfo>,
    /// What `setup` says of a provider; one not listed is ready.
    pub setups:
        Mutex<BTreeMap<crate::protocol::agents::AgentKind, crate::protocol::agents::SetupState>>,
    /// Every cloud session started, in order; the n-th is `session_cloudn`.
    pub cloud_starts: Mutex<Vec<crate::services::CloudStart>>,
    /// Every message sent to a cloud session, in order.
    pub cloud_sends: Mutex<Vec<crate::services::CloudSend>>,
    /// Set, `cloud_start` fails with it.
    pub cloud_error: Mutex<Option<String>>,
}

/// Writes a file for an allowed `Write` step: the absolute path and text.
type Writer = dyn Fn(&Path, &str) -> std::io::Result<()> + Send + Sync;

impl std::fmt::Debug for ScriptedAgent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScriptedAgent")
            .field("turns", &self.turns)
            .field("roles", &self.roles)
            .field("configs", &self.configs)
            .field("writes_files", &self.writer.is_some())
            .finish_non_exhaustive()
    }
}

impl ScriptedAgent {
    pub fn new(turns: Vec<Vec<Step>>) -> Self {
        Self {
            turns,
            ..Self::default()
        }
    }

    /// Stands in for `provider` instead of Claude, such as an ACP agent
    /// without an enforced policy.
    #[must_use]
    pub fn as_provider(mut self, provider: crate::protocol::agents::ProviderInfo) -> Self {
        self.provider = Some(provider);
        self
    }

    /// Stands in for `provider` too, such as Codex for a team's parts.
    #[must_use]
    pub fn also_provider(mut self, provider: crate::protocol::agents::ProviderInfo) -> Self {
        self.also.push(provider);
        self
    }

    /// Sessions with IDE tools of `role` play `turns` instead.
    #[must_use]
    pub fn for_role(mut self, role: ToolRole, turns: Vec<Vec<Step>>) -> Self {
        self.roles.push((role, turns));
        self
    }

    /// Allowed `Write` steps call `writer`; the core itself never touches
    /// files, so a front end that wants real changes passes one.
    #[must_use]
    pub fn writes_files(
        mut self,
        writer: impl Fn(&Path, &str) -> std::io::Result<()> + Send + Sync + 'static,
    ) -> Self {
        self.writer = Some(Arc::new(writer));
        self
    }

    /// `Signal` and `Until` steps of this agent's sessions meet those of
    /// every agent given the same `signals`, so one session can wait for
    /// another's step instead of for a guessed time.
    #[must_use]
    pub fn shares_signals(mut self, signals: &Signals) -> Self {
        self.signals = signals.clone();
        self
    }

    /// `Use` steps pass through the `PreToolUse` hook first
    /// ([`AgentHost::before_tool`]) and settle after their result, as the
    /// real runtime does, so direct mode knows the agent changed a file.
    #[must_use]
    pub fn runs_hooks(mut self) -> Self {
        self.hooks = true;
        self
    }
}

/// The pid [`ScriptedAgent`] reports for a session: 1000 plus its number
/// (`s3` runs as 1003).
pub fn fake_pid(session: &SessionId) -> u32 {
    1000 + session
        .0
        .trim_start_matches('s')
        .parse::<u32>()
        .unwrap_or(0)
}

impl AgentRuntime for ScriptedAgent {
    fn account_dir(&self, _: Option<PathBuf>) -> Option<PathBuf> {
        lock(&self.account).clone()
    }

    fn conversations(
        &self,
        _: crate::protocol::agents::AgentKind,
        _: PathBuf,
        _: Option<PathBuf>,
        limit: usize,
    ) -> BoxFuture<'_, Vec<crate::protocol::agents::TerminalConversation>> {
        let mut found = lock(&self.conversations).clone();
        found.truncate(limit);
        Box::pin(async move { found })
    }

    fn resume_command(&self, resume: ResumeCommand) -> BoxFuture<'_, Result<CommandLine>> {
        let line = CommandLine {
            program: PathBuf::from("claude"),
            args: vec!["--resume".into(), resume.id.clone().into()],
            env: Vec::new(),
            cwd: resume.cwd.clone(),
        };
        lock(&self.resume_commands).push(resume);
        Box::pin(async move { Ok(line) })
    }

    /// Claude's saved calls, mapped as its runtime maps them.
    fn tool_call(
        &self,
        _: crate::protocol::agents::AgentKind,
        name: &str,
        input: &serde_json::Value,
    ) -> crate::protocol::agents::ToolCall {
        tool(name, input.clone()).call
    }

    /// Claude, able to do everything, like the runtime it stands in for,
    /// unless it stands in for another provider.
    fn providers(&self) -> Vec<crate::protocol::agents::ProviderInfo> {
        use crate::protocol::agents::{AgentKind, Capabilities, ProviderInfo};
        if let Some(provider) = &self.provider {
            let mut all = vec![provider.clone()];
            all.extend(self.also.iter().cloned());
            return all;
        }
        let all = Capabilities {
            approvals: true,
            enforced_policy: true,
            ide_tools: true,
            read_only_role: true,
            resume: true,
            fork: true,
            interrupt: true,
            text_deltas: true,
            subagents: true,
            usage: true,
            cost: true,
            billing: true,
            accounts: true,
            images: true,
            folder_when_allowed: false,
        };
        let mut providers = vec![ProviderInfo {
            id: AgentKind::Claude,
            name: "Claude".to_owned(),
            capabilities: all,
            terminal: None,
        }];
        providers.extend(self.also.iter().cloned());
        providers
    }

    fn setup(
        &self,
        agent: crate::protocol::agents::AgentKind,
        path: Option<PathBuf>,
        _: Option<PathBuf>,
    ) -> BoxFuture<'_, crate::protocol::agents::AgentSetup> {
        let state = lock(&self.setups)
            .get(&agent)
            .cloned()
            .unwrap_or(crate::protocol::agents::SetupState::Ready);
        Box::pin(async move {
            crate::protocol::agents::AgentSetup {
                path: path.map(|p| p.to_string_lossy().into_owned()),
                executable: None,
                version: None,
                state,
                billing: None,
                api_key_in_env: false,
                install: None,
            }
        })
    }

    fn start(&self, spec: AgentSpec, host: AgentHost) -> Result<Box<dyn RunningAgent>> {
        let own = match (&spec.resume, &spec.resume_at) {
            (Some(from), Some(at)) => format!("{from}@{at}"),
            (Some(id), None) => id.clone(),
            (None, _) => format!("scripted-{}", spec.session.0),
        };
        let points = self.points.load(Ordering::SeqCst).then(|| own.clone());
        host.agent_session(own);
        // Like the real runtime, which reports after each spawn.
        host.sandboxed(lock(&self.sandbox).clone());
        host.process(fake_pid(&spec.session));
        let turns = self
            .roles
            .iter()
            .find(|(role, _)| Some(*role) == spec.tools)
            .map_or_else(|| self.turns.clone(), |(_, turns)| turns.clone());
        let background = Background::default();
        let tools = Tools {
            role: spec.tools,
            cwd: spec.cwd.clone(),
            writer: self.writer.clone(),
            hooks: self.hooks,
            background: background.clone(),
            signals: self.signals.clone(),
        };
        // A session in a terminal draws a prompt and echoes what is typed.
        let screen = spec.terminal.then(|| host.clone());
        if let Some(screen) = &screen {
            screen.screen("> ");
        }
        lock(&self.started).push(spec);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Option<String>>();
        let interrupted = Arc::new(Interrupted::default());
        let process = ScriptedProcess {
            tx,
            interrupted: interrupted.clone(),
            images: self.images.clone(),
            levels: self.levels.clone(),
            screen,
            host: host.clone(),
            background,
            plan_used: self.plan_used.clone(),
        };
        tokio::spawn(async move {
            let mut turns = turns.into_iter();
            let mut next = turns.next();
            let mut ended = 0;
            loop {
                if let Some(steps) = next.take() {
                    host.status(AgentStatus::Working);
                    interrupted.flag.store(false, Ordering::SeqCst);
                    if !play(&host, &tools, steps, &interrupted).await {
                        return;
                    }
                }
                // As the Claude runtime: a stopped turn says so before it ends.
                if interrupted.flag.load(Ordering::SeqCst) {
                    host.message(AgentMessage::Interrupted);
                }
                ended += 1;
                host.message(AgentMessage::TurnEnd {
                    usage: TurnUsage::default(),
                    point: points.as_ref().map(|own| ResumePoint {
                        conversation: own.clone(),
                        message: format!("{own}#{ended}"),
                    }),
                });
                host.status(AgentStatus::Idle);
                match rx.recv().await {
                    // A worker reads a note from Ovra alone (an overlap,
                    // say) in a turn of its own that does nothing, so the
                    // note does not play the turn meant for a reply.
                    Some(Some(text))
                        if tools.role == Some(ToolRole::Worker) && only_a_note(&text) =>
                    {
                        next = Some(Vec::new());
                    }
                    Some(Some(_)) => next = turns.next(),
                    Some(None) | None => break,
                }
            }
            host.status(AgentStatus::Stopped);
        });
        Ok(Box::new(process))
    }

    fn project_config(&self, root: PathBuf) -> BoxFuture<'_, Result<ProjectAgentConfig>> {
        Box::pin(async move {
            let config = lock(&self.configs).get(&root).cloned();
            Ok(config.unwrap_or_else(|| lock(&self.config).clone()))
        })
    }

    fn config_dirs(&self) -> BoxFuture<'_, Vec<PathBuf>> {
        Box::pin(async move { lock(&self.config_dirs).clone() })
    }

    fn plugins(&self, _: Option<PathBuf>) -> BoxFuture<'_, Vec<Plugin>> {
        Box::pin(async move { lock(&self.plugins).clone() })
    }

    fn own_servers(
        &self,
        config_dir: Option<PathBuf>,
        _: PathBuf,
    ) -> BoxFuture<'_, Vec<crate::services::OwnServer>> {
        lock(&self.own_servers_asked).push(config_dir);
        Box::pin(async move { lock(&self.own_servers).clone() })
    }

    fn market(
        &self,
        _: crate::protocol::agents::AgentKind,
        _: crate::services::PluginAccount,
    ) -> BoxFuture<'_, Result<crate::services::MarketListing>> {
        Box::pin(async move { Ok(lock(&self.market).clone()) })
    }

    /// Lists the plugin as installed and off in the person's settings; the
    /// call names the command it accepted, if any.
    fn install_plugin(
        &self,
        _: crate::protocol::agents::AgentKind,
        _: crate::services::PluginAccount,
        id: String,
        accept: Option<String>,
    ) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let accepted = accept
                .map(|c| format!(" accepting {c}"))
                .unwrap_or_default();
            lock(&self.plugin_calls).push(format!("install {id}{accepted}"));
            for found in &mut lock(&self.market).plugins {
                if found.id == id {
                    found.installed = true;
                }
            }
            lock(&self.plugins).push(Plugin {
                agent: crate::protocol::agents::AgentKind::Claude,
                name: id.split('@').next().unwrap_or(&id).to_owned(),
                id,
                ..Plugin::default()
            });
            Ok(())
        })
    }

    fn add_marketplace(
        &self,
        _: crate::protocol::agents::AgentKind,
        _: crate::services::PluginAccount,
        source: String,
    ) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            lock(&self.plugin_calls).push(format!("add {source}"));
            Ok(())
        })
    }

    fn aside(&self, spec: AgentSpec) -> BoxFuture<'_, Result<String>> {
        let answer = format!("Aside: {}", spec.prompt);
        lock(&self.asides).push(spec);
        let gate = lock(&self.aside_gate).clone();
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.notified().await;
            }
            Ok(answer)
        })
    }

    fn answer_once(&self, spec: AgentSpec) -> BoxFuture<'_, Result<String>> {
        let message = spec
            .prompt
            .rsplit_once("<message>\n")
            .and_then(|(_, rest)| rest.split_once("\n</message>"))
            .map(|(message, _)| message.trim().to_owned())
            .unwrap_or_default();
        // An edited line is answered as its new words.
        let message = message
            .split_once("<edited>\n")
            .and_then(|(_, rest)| rest.split_once("\n</edited>"))
            .map_or(message.clone(), |(new, _)| new.to_owned());
        // The person's own words, without Ovra's note of their `!` commands.
        let own = message
            .split("\n\n<ovra-note>")
            .next()
            .unwrap_or_default()
            .to_owned();
        // The branch, when the facts name one, as a real answer would.
        let branch = spec
            .prompt
            .lines()
            .find(|l| l.starts_with("Git: on branch "))
            .map(|l| format!("\n\n{}", l.trim_start_matches("Git: ")))
            .unwrap_or_default();
        // The last task the facts list by label, for a follow-up.
        let label = spec
            .prompt
            .lines()
            .rev()
            .filter_map(|l| l.strip_prefix("- T")?.split_once(':'))
            .find_map(|(n, _)| n.parse::<usize>().ok());
        // Every stopped or failed line of the project's tasks and agents.
        let ended: Vec<String> = spec
            .prompt
            .lines()
            .filter_map(|l| {
                let (kind, rest) = l.strip_prefix("- ")?.split_at_checked(1)?;
                let (n, rest) = rest.split_once(':')?;
                let ended = rest.contains(": stopped") || rest.contains(": failed");
                (matches!(kind, "A" | "T") && ended).then(|| format!("{kind}{n}"))
            })
            .collect();
        // A question the rules settle: a rules line "Always pick X." and
        // the option X.
        let by_rule = spec
            .prompt
            .split_once("<question>\n")
            .and_then(|(rules, question)| {
                rules.lines().find_map(|line| {
                    let pick = line.strip_prefix("Always pick ")?.strip_suffix('.')?;
                    let n = question.lines().find_map(|l| {
                        let (n, rest) = l.split_once(". ")?;
                        rest.contains(&format!(">{pick}<")).then_some(n)
                    })?;
                    Some(format!("OPTION {n}\nRULE {line}"))
                })
            });
        let settles = spec.prompt.contains("<question>\n");
        // Each open question the facts list, with its recommended option.
        let recommended: Vec<String> = spec
            .prompt
            .lines()
            .filter_map(|l| {
                let (n, rest) = l.strip_prefix("- Q")?.split_once(':')?;
                let before = &rest[..rest.find(" (recommended)")?];
                let at = before.rfind(". <untrusted")?;
                let option = before[..at].rsplit(' ').next()?;
                Some(format!("Q{n}={option}"))
            })
            .collect();
        // The Coordinator's own look after a report: by the person's last line.
        let follow = !spec.prompt.contains("<message>\n") && spec.prompt.contains("<conversation>");
        // The Coordinator's check of a lead's first plan: slides asked for
        // and no deck planned is a miss.
        let plan_check = (spec.prompt.contains("<asked>\n"))
            .then(|| spec.prompt.split_once("<plan>\n"))
            .flatten()
            .map(|(asked, plan)| {
                if asked.contains("slides") && !plan.contains("deck") {
                    "They asked for slides; the plan makes notes.".to_owned()
                } else {
                    "FITS".to_owned()
                }
            });
        let person = spec
            .prompt
            .lines()
            .rev()
            .find_map(|l| l.strip_prefix("Person: "))
            .unwrap_or_default()
            .to_owned();
        let spec_alone = spec.prompt.contains("set you to decide on your own");
        // Ovra's guide, sent for a `GUIDE` answer: its first section's title.
        let guided = spec.prompt.split_once("<ovra-guide>\n").map(|(_, guide)| {
            let first = guide.lines().next().unwrap_or("");
            // Asks again on keys, as a Coordinator that ignores its role would.
            if first.contains("Keyboard") {
                "GUIDE more keys".to_owned()
            } else {
                format!("From the guide: {first}")
            }
        });
        lock(&self.answered_once).push(spec);
        if let Some(error) = lock(&self.answer_error).clone() {
            return Box::pin(async move { Err(ProtocolError::new(ErrorCode::Internal, error)) });
        }
        let answer = if let Some(guided) = guided {
            guided
        } else if let Some(checked) = plan_check {
            checked
        } else if follow {
            // The person asked, or set it to decide on its own (ADR 0028).
            if person.contains("Take it on") || spec_alone {
                format!("RESUME {}", ended.join(" ")).trim_end().to_owned()
            } else if person.contains("Keep me posted") {
                "The login fix moved on.".to_owned()
            } else if person.contains("slides") {
                "Here: [slides.md](slides.md).\nNEXT: Open the slides\n- NEXT: Make a real deck"
                    .to_owned()
            } else {
                "QUIET".to_owned()
            }
        } else if settles {
            by_rule.unwrap_or_else(|| "NONE".to_owned())
        } else if own.ends_with('?') {
            format!("Answer: {own}{branch}")
        } else if let Some(note) = message.strip_prefix("Remember ") {
            format!("Noted.\nREMEMBER preference: {note}")
        } else if let (true, Some(label)) = (message.starts_with("Also"), label) {
            format!("TASK T{label}")
        } else if message.starts_with("Take both") {
            // Each pick its own, one twice: a question that takes several keeps each once.
            "ANSWER Q1=1 Q1=2 Q1=1".to_owned()
        } else if message.starts_with("Take what you recommend") {
            format!("ANSWER {}", recommended.join(" "))
        } else if let Some((word, _)) = message.strip_prefix('[').and_then(|m| m.split_once(']')) {
            // `{lt}`: a `<` the model writes that the person's line does not hold.
            word.replace("{lt}", "<")
        } else if message.starts_with("Resume") {
            format!("RESUME {}", ended.join(" ")).trim_end().to_owned()
        } else {
            "START_TASK".to_owned()
        };
        let gate = follow.then(|| lock(&self.follow_gate).clone()).flatten();
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.notified().await;
            }
            Ok(answer)
        })
    }

    /// [`Self::answer_once`], telling `partial` the answer a word at a time.
    fn answer_streaming(
        &self,
        spec: AgentSpec,
        partial: crate::services::Partial,
    ) -> BoxFuture<'_, Result<String>> {
        let answer = self.answer_once(spec);
        Box::pin(async move {
            let answer = answer.await?;
            let mut so_far = String::new();
            for word in answer.split_inclusive(' ') {
                so_far.push_str(word);
                partial(crate::services::Progress {
                    text: &so_far,
                    doing: None,
                });
            }
            Ok(answer)
        })
    }

    fn converse(
        &self,
        spec: AgentSpec,
        partial: crate::services::Partial,
    ) -> BoxFuture<'_, Result<crate::services::Conversed>> {
        let went_on = spec.resume.clone();
        let failed = went_on
            .as_ref()
            .and_then(|_| lock(&self.resume_error).clone());
        let made = {
            let mut conversed = lock(&self.conversed);
            conversed.push(went_on.clone());
            conversed.len()
        };
        let context_tokens = lock(&self.context_tokens).unwrap_or(1000);
        let gate = lock(&self.converse_gate).clone();
        if let Some(doing) = lock(&self.converse_doing).as_ref() {
            partial(crate::services::Progress {
                text: "",
                doing: Some(doing),
            });
        }
        let answer = self.answer_streaming(spec, partial);
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.notified().await;
            }
            if let Some(error) = failed {
                return Err(ProtocolError::new(ErrorCode::Internal, error));
            }
            Ok(crate::services::Conversed {
                text: answer.await?,
                conversation: Some(went_on.unwrap_or_else(|| format!("conv-{made}"))),
                context_tokens,
            })
        })
    }

    fn cloud_start(
        &self,
        start: crate::services::CloudStart,
    ) -> BoxFuture<'_, Result<crate::services::CloudSession>> {
        let error = lock(&self.cloud_error).clone();
        let mut starts = lock(&self.cloud_starts);
        starts.push(start);
        let id = format!("session_cloud{}", starts.len());
        Box::pin(async move {
            match error {
                Some(e) => Err(ProtocolError::new(ErrorCode::Unavailable, e)),
                None => Ok(crate::services::CloudSession {
                    url: format!("https://claude.ai/code/{id}"),
                    id,
                }),
            }
        })
    }

    fn cloud_send(&self, send: crate::services::CloudSend) -> BoxFuture<'_, Result<()>> {
        lock(&self.cloud_sends).push(send);
        Box::pin(async { Ok(()) })
    }

    fn ask_once(&self, spec: AgentSpec) -> BoxFuture<'_, Result<String>> {
        let edited = edited(&spec.prompt);
        lock(&self.asked_once).push(spec);
        let answer = lock(&self.once).clone().or(edited);
        Box::pin(async move {
            answer.ok_or_else(|| ProtocolError::new(ErrorCode::Unavailable, "no answer"))
        })
    }
}

/// The answer to an edit (`docs/specs/inline-edit.md`) when `once` is
/// not set: the selection with its lines that are not blank in capitals,
/// in a fence.
fn edited(prompt: &str) -> Option<String> {
    if !prompt.starts_with(crate::agents::edit::PROMPT_START) {
        return None;
    }
    let mut lines = prompt
        .lines()
        .skip_while(|l| !l.starts_with("The selection, lines"));
    lines.next()?;
    let fence = lines.next()?;
    let selection: Vec<String> = lines
        .take_while(|l| *l != fence)
        .map(str::to_uppercase)
        .collect();
    Some(format!("```\n{}\n```", selection.join("\n")))
}

/// Whether `text` is notes from Ovra and nothing else, as
/// [`crate::provenance`] marks them.
fn only_a_note(text: &str) -> bool {
    text.split("\n\n<ovra-note>\n")
        .enumerate()
        .all(|(i, part)| {
            let part = if i == 0 {
                part.strip_prefix("<ovra-note>\n")
            } else {
                Some(part)
            };
            part.and_then(|rest| rest.strip_suffix("\n</ovra-note>"))
                .is_some_and(|note| !note.contains("</ovra-note>"))
        })
}

/// What a scripted session's allowed tool calls reach.
struct Tools {
    role: Option<ToolRole>,
    cwd: PathBuf,
    writer: Option<Arc<Writer>>,
    hooks: bool,
    background: Background,
    signals: Signals,
}

/// Names that scripted sessions mark done ([`Step::Signal`]) and wait for
/// ([`Step::Until`]); shared by the agents given the same one.
#[derive(Debug, Clone, Default)]
pub struct Signals(Arc<(Mutex<Vec<&'static str>>, tokio::sync::Notify)>);

impl Signals {
    fn signal(&self, name: &'static str) {
        lock(&self.0.0).push(name);
        self.0.1.notify_waiters();
    }

    async fn until(&self, name: &'static str) {
        loop {
            let notified = self.0.1.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if lock(&self.0.0).contains(&name) {
                return;
            }
            notified.await;
        }
    }
}

#[cfg(test)]
mod signal_tests {
    use super::Signals;
    use crate::fakes::wait;

    #[tokio::test]
    async fn a_session_waits_for_a_named_step_and_not_for_another() {
        let signals = Signals::default();
        let waiting = tokio::spawn({
            let signals = signals.clone();
            async move { signals.until("lead waits").await }
        });
        wait::settle().await;
        signals.signal("other");
        wait::settle().await;
        assert!(!waiting.is_finished());
        signals.signal("lead waits");
        assert!(waiting.await.is_ok());
        // A name already signalled lets the next one through at once.
        signals.until("lead waits").await;
    }
}

/// What a scripted session runs in the background, shared by its script
/// and its process.
#[derive(Debug, Clone, Default)]
struct Background(Arc<Mutex<Vec<&'static str>>>);

impl Background {
    fn set(&self, host: &AgentHost, ids: Vec<&'static str>) {
        let tasks = ids
            .iter()
            .map(|id| crate::services::BackgroundTask {
                id: (*id).to_owned(),
                description: (*id).to_owned(),
                // A `watch:` id stands for a watch (the agent's `Monitor`).
                kind: if id.starts_with("watch:") {
                    crate::protocol::agents::BackgroundKind::Watch
                } else {
                    crate::protocol::agents::BackgroundKind::Command
                },
            })
            .collect();
        *lock(&self.0) = ids;
        host.background(tasks);
    }
}

impl Tools {
    /// The result of an allowed call: output and whether it is an error.
    async fn run(&self, host: &AgentHost, tool: &str, input: serde_json::Value) -> (String, bool) {
        if let Some(name) = tool.strip_prefix(crate::orchestration::IDE_TOOL_PREFIX) {
            let Some(role) = self.role else {
                return ("this session has no Ovra tools".to_owned(), true);
            };
            let call = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": name, "arguments": input}});
            let result = host.call_ide(role, call).await.unwrap_or_default();
            let result = &result["result"];
            let text = result["content"][0]["text"].as_str().unwrap_or("no answer");
            return (text.to_owned(), result["isError"] == true);
        }
        if let ("Write", Some(writer)) = (tool, &self.writer) {
            let path = self
                .cwd
                .join(input["file_path"].as_str().unwrap_or_default());
            let content = input["content"].as_str().unwrap_or_default();
            return match writer(&path, content) {
                Ok(()) => ("done".to_owned(), false),
                Err(e) => (e.to_string(), true),
            };
        }
        ("done".to_owned(), false)
    }
}

/// Plays one turn; `false` if the session failed.
async fn play(
    host: &AgentHost,
    tools: &Tools,
    steps: Vec<Step>,
    interrupted: &Interrupted,
) -> bool {
    for (n, step) in steps.into_iter().enumerate() {
        if interrupted.flag.load(Ordering::SeqCst) {
            break;
        }
        match step {
            Step::Say(text) => host.message(AgentMessage::AssistantText {
                at_ms: None,
                text: text.to_owned(),
                parent: None,
            }),
            Step::Stream(text) => {
                stream(host, text);
                host.message(AgentMessage::AssistantText {
                    at_ms: None,
                    text: text.to_owned(),
                    parent: None,
                });
            }
            Step::Partial(text) => {
                stream(host, text);
                interrupted.wait().await;
            }
            Step::Use { tool, input } => {
                let id = format!("tool{n}");
                let request = self::tool(tool, input.clone());
                host.message(AgentMessage::ToolUse {
                    id: id.clone(),
                    name: tool.to_owned(),
                    input: input.clone(),
                    call: request.call.clone(),
                    parent: None,
                });
                let refused = if tools.hooks {
                    match host.before_tool(Some(&id), &request).await {
                        BeforeTool::Deny(why) => Some(why),
                        BeforeTool::Proceed | BeforeTool::Ask(_) | BeforeTool::Contain(_) => None,
                    }
                } else {
                    None
                };
                let (output, is_error) = match refused {
                    Some(why) => (why, true),
                    None => {
                        let answer = host.ask(request, None, None).await;
                        match answer.decision {
                            Decision::Allow => tools.run(host, tool, input).await,
                            Decision::Deny => (answer.message.unwrap_or_default(), true),
                        }
                    }
                };
                host.message(AgentMessage::ToolResult {
                    tool_use_id: id,
                    output,
                    is_error,
                    parent: None,
                });
                if tools.hooks {
                    host.tools_settled().await;
                }
            }
            Step::Fail(message) => {
                host.status(AgentStatus::Failed {
                    message: message.to_owned(),
                });
                return false;
            }
            Step::Wait(ms) => tokio::time::sleep(std::time::Duration::from_millis(ms)).await,
            Step::Signal(name) => tools.signals.signal(name),
            Step::Until(name) => tools.signals.until(name).await,
            Step::Background(ids) => tools.background.set(host, ids.to_vec()),
        }
    }
    true
}

/// Writes `text` as deltas of a word each.
fn stream(host: &AgentHost, text: &str) {
    for word in text.split_inclusive(' ') {
        host.text_delta(word.to_owned());
    }
}

/// `flag` is set by an interrupt until the next turn starts; `wake` ends a
/// [`Step::Partial`] at an interrupt or a stop.
#[derive(Debug, Default)]
struct Interrupted {
    flag: AtomicBool,
    stopped: AtomicBool,
    wake: tokio::sync::Notify,
}

impl Interrupted {
    fn set(&self) {
        self.flag.store(true, Ordering::SeqCst);
        self.wake.notify_one();
    }

    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.wake.notify_one();
    }

    async fn wait(&self) {
        while !self.flag.load(Ordering::SeqCst) && !self.stopped.load(Ordering::SeqCst) {
            self.wake.notified().await;
        }
    }
}

#[derive(Debug)]
struct ScriptedProcess {
    tx: tokio::sync::mpsc::UnboundedSender<Option<String>>,
    interrupted: Arc<Interrupted>,
    images: Arc<Mutex<Vec<AgentImage>>>,
    levels: Arc<Mutex<Vec<Level>>>,
    /// The host of a session in a terminal, which shows what is typed.
    screen: Option<AgentHost>,
    host: AgentHost,
    background: Background,
    plan_used: Arc<Mutex<Option<u32>>>,
}

impl RunningAgent for ScriptedProcess {
    fn background_output(
        &self,
        job: &str,
    ) -> crate::services::BoxFuture<'static, Result<crate::protocol::agents::BackgroundOutput>>
    {
        let known = lock(&self.background.0).contains(&job);
        let output = format!("output of {job}");
        Box::pin(async move {
            if !known {
                return Err(ProtocolError::new(ErrorCode::NotFound, "no such task"));
            }
            Ok(crate::protocol::agents::BackgroundOutput {
                output,
                truncated: false,
            })
        })
    }

    fn stop_background(&self, job: &str) -> Result<()> {
        let mut ids = lock(&self.background.0).clone();
        ids.retain(|id| *id != job);
        self.background.set(&self.host, ids);
        Ok(())
    }

    fn send(&self, text: String) -> Result<()> {
        self.tx
            .send(Some(text))
            .map_err(|_| ProtocolError::new(ErrorCode::Conflict, "the session has ended"))
    }

    fn send_with_images(&self, text: String, images: Vec<AgentImage>) -> Result<()> {
        lock(&self.images).extend(images);
        self.send(text)
    }

    fn interrupt(&self) -> Result<()> {
        self.interrupted.set();
        Ok(())
    }

    fn set_level(&self, level: Level) -> Result<()> {
        lock(&self.levels).push(level);
        Ok(())
    }

    fn context(&self) -> crate::services::BoxFuture<'static, Result<ContextBreakdown>> {
        use crate::protocol::agents::{ContextPart, ContextPartKind};
        let part = |name: &str, tokens, kind| ContextPart {
            name: name.to_owned(),
            tokens,
            kind,
        };
        Box::pin(async move {
            Ok(ContextBreakdown {
                used: 21_000,
                window: 200_000,
                parts: vec![
                    part("System prompt", 8_000, ContextPartKind::Used),
                    part("System tools", 4_000, ContextPartKind::Used),
                    part("Messages", 9_000, ContextPartKind::Used),
                    part("Autocompact buffer", 33_000, ContextPartKind::Buffer),
                    part("Free space", 146_000, ContextPartKind::Free),
                ],
            })
        })
    }

    fn plan_usage(&self) -> crate::services::BoxFuture<'static, Result<Vec<PlanWindow>>> {
        let window = |name: &str, used_percent| PlanWindow {
            name: name.to_owned(),
            used_percent,
            resets_at_ms: Some(1_795_000_000_000),
        };
        let used = lock(&self.plan_used).unwrap_or(42);
        Box::pin(async move { Ok(vec![window("5 hours", used), window("Week", 63)]) })
    }

    fn screen_input(&self, data: &str) -> Result<()> {
        match &self.screen {
            Some(host) => {
                host.screen(data);
                Ok(())
            }
            None => Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this session has no terminal",
            )),
        }
    }

    fn screen_resize(&self, _: crate::protocol::terminals::TermSize) -> Result<()> {
        self.screen_input("")
    }

    fn stop(&self) {
        self.interrupted.stop();
        let _ = self.tx.send(None);
    }
}
