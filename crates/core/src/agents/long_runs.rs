//! Long runs Ovra owns for agents (`docs/specs/long-runs.md`, ADR 0029):
//! `run_long` runs a command outside the agent's process, so it outlives
//! that process restarting. The command is decided as the session's own
//! shell call would be and wrapped by the same sandbox where the session's
//! commands are; it never gets more. It shows in the session's background
//! list, and its end wakes the agent with an Ovra note.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::profile::{self, Profiler};
use super::{AgentHost, BeforeTool, SessionView, ToolRequest, now_ms, requests};
use crate::Core;
use crate::protocol::agents::{
    AgentKind, BackgroundJob, BackgroundKind, BackgroundOutput, BoundaryGrant, MessageFrom,
    SessionId, ToolCall, ToolKind,
};
use crate::protocol::permissions::{Decision, PermissionReason};
use crate::protocol::policy::AccessLevel;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{CommandLine, SandboxProfile, ToolCaller, ToolRole};

type Result<T> = std::result::Result<T, ProtocolError>;

/// The longest command and description, as `tools.json` says.
const MAX_COMMAND: usize = 20_000;
const MAX_DESCRIPTION: usize = 200;
/// The longest command `profile_run` takes, as `tools.json` says.
const MAX_PROFILED: usize = 16_000;
/// How much of a log's end the agent's note and the background line get.
const TAIL_BYTES: usize = 8_000;
/// The shell a run's command goes through, as the agent's own Bash.
const SHELL: &str = "/bin/sh";
/// What the person is told when asked about such a command.
const TYPES_UNASKED: &str =
    "It runs in a terminal the agent types into: what it types there is not asked about.";

/// The runs that have not ended, by id.
#[derive(Debug, Default)]
pub(crate) struct State(Mutex<Inner>);

#[derive(Debug, Default)]
struct Inner {
    last: u64,
    runs: BTreeMap<String, Run>,
}

#[derive(Debug)]
struct Run {
    session: SessionId,
    description: String,
    log: PathBuf,
    /// Its session was stopped by the person: nobody is told it ended.
    quiet: bool,
    /// It runs under this profiler (`profile_run`): its end tells where
    /// the time went.
    profiler: Option<Profiler>,
}

impl State {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

type Changed = Option<(Vec<BackgroundJob>, bool)>;

impl SessionView<'_> {
    fn add_long_run(&mut self, job: BackgroundJob) -> Changed {
        self.session.long_runs.push(job);
        self.refresh_background(None)
    }

    fn end_long_run(&mut self, id: &str) -> Changed {
        self.session.long_runs.retain(|j| j.id != id);
        self.refresh_background(Some(id))
    }
}

impl Core {
    /// `run_long`: runs `command` for the caller's session in its folder,
    /// as its own shell call would run (decided and contained the same
    /// way), with its output to a log in Ovra's data. Answers at once;
    /// the agent hears of the end in an Ovra note.
    pub async fn run_long(
        &self,
        caller: &ToolCaller,
        command: &str,
        description: &str,
    ) -> Result<String> {
        self.start_run(caller, command, command, description, None)
            .await
    }

    /// `profile_run`: runs `command` as [`Core::run_long`] does, under the
    /// profiler for its language (`docs/specs/profiler.md`); its end tells
    /// the agent where the time went. The person is asked about the
    /// wrapped command, the one that runs.
    pub async fn profile_run(
        &self,
        caller: &ToolCaller,
        command: &str,
        description: &str,
    ) -> Result<String> {
        // Room for the wrapper within the longest command.
        if command.len() > MAX_PROFILED {
            return Err(bad("the command is too long"));
        }
        let profiler = Profiler::of(command.trim()).map_err(|why| bad(&why))?;
        let wrapped = profiler.wrap(command.trim());
        self.start_run(caller, &wrapped, command, description, Some(profiler))
            .await
    }

    /// Runs `command`, the agent's `own` command or its wrapping; `own`
    /// says which places it needs.
    async fn start_run(
        &self,
        caller: &ToolCaller,
        command: &str,
        own: &str,
        description: &str,
        profiler: Option<Profiler>,
    ) -> Result<String> {
        let (command, description) = (command.trim(), description.trim());
        let session = &caller.session;
        // A run that would wait for a place is turned back before the
        // person is asked about it: asked now, it would be asked again.
        crate::places::check_long(self, session, &caller.project, own.trim())
            .await
            .map_err(|words| unavailable(&words))?;
        let (line, host, _, _) = self
            .agent_command_as(caller, command, description, false, None, Some(own))
            .await?;
        let data = self
            .data_dir()
            .ok_or_else(|| unavailable("Ovra keeps no data here for a log"))?;
        let id = {
            let mut state = self.long_run_state().lock();
            state.last += 1;
            format!("ovra-run-{}", state.last)
        };
        // A build or a boot takes its place for as long as the run lasts
        // (`docs/specs/computer-limits.md`), or waits for one as a shell
        // call would.
        crate::places::take_long(self, session, &caller.project, &id, own.trim())
            .await
            .map_err(|words| unavailable(&words))?;
        let started = self
            .start_taken(
                caller,
                id.clone(),
                (line, host),
                description,
                profiler,
                data,
            )
            .await;
        if started.is_err() {
            crate::places::call_ended(self, session, Some(&id));
        }
        started
    }

    /// [`Self::start_run`] once its places are taken: run `id` of `line`.
    async fn start_taken(
        &self,
        caller: &ToolCaller,
        id: String,
        (line, host): (CommandLine, AgentHost),
        description: &str,
        profiler: Option<Profiler>,
        data: &Path,
    ) -> Result<String> {
        let session = &caller.session;
        let sessions = self.sessions();
        let log = data
            .join("long-runs")
            .join(&session.0)
            .join(format!("{id}.log"));
        self.long_run_state().lock().runs.insert(
            id.clone(),
            Run {
                session: session.clone(),
                description: description.to_owned(),
                log: log.clone(),
                quiet: false,
                profiler,
            },
        );
        let job = BackgroundJob {
            id: id.clone(),
            description: description.to_owned(),
            kind: BackgroundKind::Command,
            started_ms: now_ms(),
        };
        // Stopped or ended while the person was asked: it does not start.
        let added = sessions.find(session, |s| {
            let live = !s.stopping() && !s.status().is_ended();
            live.then(|| s.add_long_run(job))
        });
        let changed = match added {
            Ok(Some(changed)) => changed,
            Ok(None) | Err(_) => {
                self.long_run_state().lock().runs.remove(&id);
                return Err(conflict("the session is not running"));
            }
        };
        if let Some(changed) = changed {
            host.background_changed(changed);
        }
        let weak = self.downgrade();
        let ended_id = id.clone();
        let runtime = tokio::runtime::Handle::current();
        let ended = Box::new(move |code: Option<i32>| {
            if let Some(core) = weak.upgrade() {
                runtime.spawn(async move { ended(&core, &ended_id, code).await });
            }
        });
        if let Err(err) = self.long_runs().start(&id, line, log.clone(), ended) {
            self.long_run_state().lock().runs.remove(&id);
            if let Some(changed) = sessions.find(session, |s| s.end_long_run(&id))? {
                host.background_changed(changed);
            }
            return Err(err);
        }
        self.logs().add(
            crate::logs::NewSource {
                project: caller.project.clone(),
                session: Some(session.clone()),
                kind: crate::protocol::logs::LogSourceKind::Run,
                key: id.clone(),
                label: description.to_owned(),
            },
            Some(std::sync::Arc::new(crate::logs::sources::RunLog::new(
                log.clone(),
                // A profile is no output for people.
                profiler.map(|_| profile::MARKER),
            ))),
        );
        // The person stopped the session while it started: it stops too.
        let quiet = self
            .long_run_state()
            .lock()
            .runs
            .get(&id)
            .is_some_and(|r| r.quiet);
        if quiet {
            self.long_runs().stop(&id);
            return Err(conflict("the session is not running"));
        }
        let tells = match profiler {
            Some(profiler) => format!("where the time went ({})", profiler.name()),
            None => "the end of its output".to_owned(),
        };
        Ok(format!(
            "Started \"{description}\" as {id}, outside your process: it keeps running if \
             your process restarts. Ovra sends you its exit code and {tells} when it ends; go \
             on with other work or end your turn meanwhile. Log: {}",
            log.display()
        ))
    }

    /// Decides `command` for the caller's session as its own shell call
    /// would be decided (refused, asked or allowed by the same rules) and
    /// puts it where that call would run: in the session's folder, in the
    /// sandbox when its commands run there. `interactive`: it runs in a
    /// terminal the agent types into (`term_open`). The flag says whether
    /// it was let run only because Claude's classifier judges what the
    /// agent types ([`classified`]).
    pub(crate) async fn agent_command(
        &self,
        caller: &ToolCaller,
        command: &str,
        description: &str,
        interactive: bool,
    ) -> Result<(CommandLine, AgentHost, bool)> {
        let (line, host, _, classified) = self
            .agent_command_as(caller, command, description, interactive, None, None)
            .await?;
        Ok((line, host, classified))
    }

    /// [`Core::agent_command`] for `command`, but what runs is the shell
    /// line `runs`: a program that runs `command` itself, such as a debug
    /// adapter told to launch it (`docs/specs/debugger.md`). The flag says
    /// whether it runs in the sandbox, the second as [`Core::agent_command`]'s.
    /// `own`: the agent's own words where `command` wraps them (a profiled
    /// run), as its tool call carried them.
    pub(crate) async fn agent_command_as(
        &self,
        caller: &ToolCaller,
        command: &str,
        description: &str,
        interactive: bool,
        runs: Option<&str>,
        own: Option<&str>,
    ) -> Result<(CommandLine, AgentHost, bool, bool)> {
        let (command, description) = (command.trim(), description.trim());
        if command.is_empty() || command.len() > MAX_COMMAND {
            return Err(bad("the command is empty or too long"));
        }
        if description.is_empty() || description.len() > MAX_DESCRIPTION {
            return Err(bad("the description is empty or too long"));
        }
        // The person reads it as one line: none may fake or hide a part.
        if description
            .chars()
            .any(|c| c == '\n' || crate::untrusted::hides_text(c))
        {
            return Err(bad(
                "the description has line breaks, control or text-direction characters",
            ));
        }
        if caller.role != ToolRole::Worker {
            return Err(forbidden("a coordinator runs no commands; a worker does"));
        }
        let session = &caller.session;
        let sessions = self.sessions();
        let (cwd, reported, spec, access, key_names) = sessions
            .find(session, |s| {
                let live = !s.stopping() && !s.status().is_ended();
                live.then(|| {
                    let info = s.info();
                    (
                        s.launch().map(|l| l.cwd),
                        info.sandbox,
                        s.spec(),
                        info.access,
                        s.key_names(),
                    )
                })
            })?
            .ok_or_else(|| conflict("the session is not running"))?;
        let cwd = cwd.ok_or_else(|| conflict("the session's folder is not known"))?;
        let host = AgentHost::new(
            session.clone(),
            caller.project.clone(),
            sessions.clone(),
            self.sink(),
        );
        // Outside the sandbox, nothing the person's own Claude settings deny.
        let unwrapped = if reported.is_some() {
            None
        } else {
            match &spec {
                Some(spec) if spec.agent != AgentKind::Claude => None,
                Some(spec) => {
                    let mut folders = vec![spec.cwd.clone()];
                    if let Ok(project) = self.project_store().get(&caller.project) {
                        folders.push(PathBuf::from(project.root));
                    }
                    let account = self.agent_runtime().account_dir(spec.config_dir.clone());
                    super::claude_deny::refusal(self, account, &folders, command).await
                }
                None => Some(conflict("the session's settings are not known")),
            }
        };
        // Claude runs in its auto mode (as its first line said) and decides
        // at Auto: its classifier judged the tool call that carries the
        // command, as it judges a Bash call. Not a call from the agent's
        // script (`run_code`): the classifier judged only the script, never
        // the command it builds. Nor one the CLI asked about: its
        // classifier did not pass it, so the person decides.
        // A script's call never takes the record a direct call left.
        let from_code = crate::code::from_code(session);
        let prompted = !from_code && host.take_prompted(own.unwrap_or(command));
        let claudes = spec.as_ref().is_some_and(|s| s.agent == AgentKind::Claude)
            && classified(self, session)
            && !from_code
            && !prompted;
        let typed = match (interactive, reported.is_some()) {
            (false, _) if prompted => Typed::Prompted,
            (false, _) => Typed::No { passed: claudes },
            (true, true) => Typed::InSandbox,
            // Nothing asks at Bypass (ADR 0024), on a remote machine only
            // with its switch.
            (true, false)
                if access == Some(AccessLevel::Bypass)
                    && self.allows_level(AccessLevel::Bypass) =>
            {
                Typed::Unboxed { bypass: true }
            }
            // In Claude's auto mode at Auto its classifier judges every
            // `term_send` call too, so what the agent types is checked as
            // its Bash calls are.
            (true, false) if claudes => Typed::Classified,
            // The CLI asked about it: no classifier passed it, so the
            // person decides, each time, as below.
            (true, false) => Typed::Unboxed { bypass: false },
        };
        let contained = decide(&host, command, description, unwrapped, typed).await?;
        // Where the session's commands run in the sandbox, so does this:
        // the agent itself runs in it, or each of its commands is put there.
        let boxed = reported.is_some() || contained.is_some();
        // Outside it, the keys its agent got as variables, read afresh (a
        // key turned off since is left out); in it, the netproxy adds them
        // as for the agent.
        let env = if boxed || key_names.is_empty() {
            Vec::new()
        } else {
            super::requests::key_variables(self, &caller.project)
                .await
                .into_iter()
                .filter(|(name, _)| key_names.contains(name))
                .map(|(name, value)| (name.variable.into(), Some(value.expose().into())))
                .collect()
        };
        let line = CommandLine {
            program: PathBuf::from(SHELL),
            args: vec!["-c".into(), runs.unwrap_or(command).into()],
            env,
            cwd,
        };
        let line = if boxed {
            // A contained command gets the task's grants, as the session's
            // own contained shell call does.
            let profile = spec
                .map(|spec| SandboxProfile {
                    grants: contained.unwrap_or(spec.sandbox.grants.clone()),
                    agent_state: None,
                    ..spec.sandbox
                })
                .ok_or_else(|| conflict("the session's sandbox is not known"))?;
            let sandbox = self
                .sandbox()
                .ok_or_else(|| unavailable("this computer has no sandbox for the command"))?;
            sandbox.wrap(&profile, line).map_err(|e| {
                unavailable(&format!(
                    "Ovra could not run this command in the sandbox: {}",
                    e.message
                ))
            })?
        } else {
            line
        };
        Ok((line, host, boxed, typed == Typed::Classified))
    }
}

/// Whether `session`'s calls are judged by Claude's classifier now: it runs
/// in Claude's auto mode and decides at Auto. A level lowered meanwhile
/// holds at once, though the agent still runs in auto mode.
pub(crate) fn classified(core: &Core, session: &SessionId) -> bool {
    let auto_mode = core
        .sessions()
        .find(session, |s| s.auto_mode())
        .unwrap_or(false);
    auto_mode && super::decides_at(core, session) == Some(AccessLevel::Auto)
}

/// Decides the command as the session's own shell call: refused, asked or
/// allowed by the same rules. `Some`: it runs in the sandbox unasked, with
/// these grants. Otherwise it runs as decided, `unwrapped` refuses it
/// first when it would go outside the sandbox.
async fn decide(
    host: &AgentHost,
    command: &str,
    description: &str,
    unwrapped: Option<ProtocolError>,
    typed: Typed,
) -> Result<Option<Vec<BoundaryGrant>>> {
    let tool = ToolRequest {
        name: "Bash".to_owned(),
        input: serde_json::json!({"command": command, "description": description}),
        call: ToolCall {
            kind: ToolKind::Execute,
            command: Some(command.to_owned()),
            ..ToolCall::default()
        },
        written: None,
    };
    let typed_into = !matches!(typed, Typed::No { .. } | Typed::Prompted);
    let reason = match host.before_tool_as(None, &tool, typed_into).await {
        BeforeTool::Deny(why) => return Err(forbidden(&why)),
        BeforeTool::Contain(grants) => return Ok(Some(grants)),
        BeforeTool::Ask(text) => Some(text),
        BeforeTool::Proceed => None,
    };
    if let Some(refused) = unwrapped {
        return Err(refused);
    }
    let answer = match typed {
        // Claude's classifier let the tool call through, command and all:
        // at Auto what no rule of the person's decides runs, as its own
        // Bash call would (ADR 0032, amendment 2026-12-10).
        Typed::No { passed: true } | Typed::Classified => {
            let reason = reason.map(|text| PermissionReason { text, kind: None });
            host.ask_passed(tool, None, reason).await
        }
        // The CLI asked about the tool call that carries it: the person
        // decides, as for a Bash call the classifier did not pass.
        Typed::Prompted => {
            let reason = reason.map(|text| PermissionReason { text, kind: None });
            host.ask(tool, None, reason).await
        }
        // Where the agent's own settings might let a command run unasked,
        // this follows only Ovra's rules: never less asked than the
        // agent's call. No classifier judged it: at Auto it is decided as
        // at Full access.
        Typed::No { passed: false } => {
            let reason = reason.map(|text| PermissionReason { text, kind: None });
            host.ask_unseen(tool, None, reason).await
        }
        // What it types stays in the sandbox, as its Bash calls do. At
        // Bypass nothing asks, as for Bash (unless plan first holds).
        Typed::InSandbox | Typed::Unboxed { bypass: true } => {
            let text = reason.map_or(TYPES_UNASKED.to_owned(), |r| format!("{r} {TYPES_UNASKED}"));
            let reason = Some(PermissionReason { text, kind: None });
            host.ask(tool, None, reason).await
        }
        // No rule saw what it will type: the person decides each time, and
        // is offered no rule that would open it unasked later.
        Typed::Unboxed { bypass: false } => {
            let text = reason.map_or(TYPES_UNASKED.to_owned(), |r| format!("{r} {TYPES_UNASKED}"));
            let reason = Some(PermissionReason { text, kind: None });
            let never = |_: Option<&std::path::Path>, _: Option<&_>| None.into();
            host.ask_person(&tool, None, reason, never).await
        }
    };
    match answer.decision {
        Decision::Allow => Ok(None),
        Decision::Deny => {
            Err(forbidden(&answer.message.unwrap_or_else(|| {
                "The command was not allowed.".to_owned()
            })))
        }
    }
}

/// How a command's later input is decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Typed {
    /// It gets none (`run_long`); `passed`: Claude's classifier let its
    /// tool call through in auto mode at Auto.
    No { passed: bool },
    /// It gets none, and the CLI asked about its tool call in auto mode at
    /// Auto: its classifier did not pass it.
    Prompted,
    /// The agent types into it, inside the sandbox that holds its Bash
    /// calls too.
    InSandbox,
    /// The agent types into it outside any sandbox, unless the command
    /// turns out contained: no check sees what it types.
    Unboxed { bypass: bool },
    /// The agent types into it outside any sandbox, in Claude's auto mode
    /// at Auto: the classifier judged `term_open` and judges each
    /// `term_send` as it judges a Bash call, so the command is decided as a
    /// long run's is at Auto (ADR 0032).
    Classified,
}

/// The run `id` ended with `code`: it leaves the list, and its agent hears
/// of it unless the person stopped the session.
async fn ended(core: &Core, id: &str, code: Option<i32>) {
    let Some(run) = core.long_run_state().lock().runs.remove(id) else {
        return;
    };
    // Its build or simulator place frees for whoever waits.
    crate::places::call_ended(core, &run.session, Some(id));
    let source = format!("run:{id}");
    // The run's own last lines come first, then how it ended.
    core.logs().pull_source(core, &source);
    if let Some(code) = code.filter(|c| *c != 0) {
        core.logs().push(
            &source,
            Some(crate::protocol::logs::LogLevel::Error),
            &format!("Ended with exit code {code}"),
        );
    }
    core.logs().end(&source);
    let sessions = core.sessions();
    let Ok((changed, project)) =
        sessions.find(&run.session, |s| (s.end_long_run(id), s.info().project))
    else {
        return;
    };
    let host = AgentHost::new(
        run.session.clone(),
        project.clone(),
        sessions.clone(),
        core.sink(),
    );
    if let Some(changed) = changed {
        host.background_changed(changed);
    }
    if run.quiet {
        return;
    }
    let pace = crate::orchestration::pace_of(core, &project);
    let note = match run.profiler {
        Some(profiler) => {
            // Up to 32 MB read and parsed: off the async threads.
            let runs = core.long_runs_shared();
            let read = (run.description.clone(), run.log.clone());
            let read_note = tokio::task::spawn_blocking(move || {
                let log = runs.tail(&read.1, PROFILE_BYTES);
                profile_note(&read.0, &read.1, profiler, code, log.ok())
            })
            .await;
            match read_note {
                Ok((text, Some(stacks))) => {
                    profile::keep(core, id, &run.session, &run.description, profiler, stacks);
                    text
                }
                Ok((text, None)) => text,
                Err(_) => note((&run.description, &run.log), code, None),
            }
        }
        None => note(
            (&run.description, &run.log),
            code,
            core.long_runs().tail(&run.log, tail_bytes(code, pace)).ok(),
        ),
    };
    let ctx = core.agents_ctx();
    let parts = vec![(note, MessageFrom::Ovra)];
    let ended = sessions
        .find(&run.session, |s| s.status().is_ended())
        .unwrap_or(true);
    // Best effort: a session that cannot take it now shows the run's end
    // in its background line no more, and its log stays.
    let _ = if ended {
        requests::resume(&ctx, run.session.clone(), parts)
            .await
            .map(drop)
    } else {
        requests::send(&ctx, run.session.clone(), parts)
    };
}

/// How much of a run's output its agent reads: a run that passed needs only
/// its summary, unless the project's Pace is Max or Ultra; a failed or stopped run
/// gives all of [`TAIL_BYTES`] (`docs/specs/coordinator-setup.md` §4).
fn tail_bytes(code: Option<i32>, pace: crate::protocol::team::Pace) -> usize {
    use crate::protocol::team::Pace;
    if code == Some(0) && !matches!(pace, Pace::Max | Pace::Ultra) {
        PASSED_TAIL_BYTES
    } else {
        TAIL_BYTES
    }
}

/// The end of a passed run's output its agent reads: its summary.
const PASSED_TAIL_BYTES: usize = 1_500;

/// The most of a profiled run's log read back: its output and profile.
const PROFILE_BYTES: usize = 32 << 20;

/// What the agent is told when a profiled run ended: where the time went,
/// and the end of the command's own output; and the stacks, when the
/// profile was there.
fn profile_note(
    description: &str,
    log_path: &std::path::Path,
    profiler: Profiler,
    code: Option<i32>,
    log: Option<(String, bool)>,
) -> (String, Option<profile::Stacks>) {
    let Some((own, data)) = log.as_ref().and_then(|(text, _)| profile::split(text)) else {
        // The wrapper never got to the profile: the log says why.
        let tail = log.map(|(text, more)| {
            let end = text.len().saturating_sub(TAIL_BYTES);
            let end = (end..=text.len())
                .find(|&at| text.is_char_boundary(at))
                .unwrap_or(text.len());
            (text[end..].to_owned(), more || end > 0)
        });
        return (note((description, log_path), code, tail), None);
    };
    let mut text = note((description, log_path), code, None)
        .lines()
        .take(2)
        .collect::<Vec<_>>()
        .join("\n");
    let stacks = profiler.read(data);
    let summary = profile::summary(&stacks);
    text.push_str(&format!(
        "\nWhere the time went ({}):\n{}",
        profiler.name(),
        crate::untrusted::untrusted("profile", &summary)
    ));
    let start = own.len().saturating_sub(PASSED_TAIL_BYTES);
    let start = (start..=own.len())
        .find(|&at| own.is_char_boundary(at))
        .unwrap_or(own.len());
    let own = own[start..].trim();
    if !own.is_empty() {
        text.push_str(&format!(
            "\nThe end of its output:\n{}",
            crate::untrusted::untrusted("long run", own)
        ));
    }
    (text, Some(stacks))
}

/// What the agent is told when a run ended. The first line is the one the
/// person reads in the transcript.
fn note(run: (&str, &Path), code: Option<i32>, tail: Option<(String, bool)>) -> String {
    let how = match code {
        Some(code) => format!("ended with exit code {code}"),
        None => "was stopped".to_owned(),
    };
    let mut note = format!(
        "Your long run \"{}\" {how}.\nLog: {}\n",
        run.0,
        run.1.display()
    );
    match tail {
        Some((text, more)) => {
            let what = if more {
                "The end of its output"
            } else {
                "Its output"
            };
            note.push_str(&format!(
                "{what}:\n{}",
                crate::untrusted::untrusted("long run", &text)
            ));
        }
        None => note.push_str("Ovra could not read its log."),
    }
    note
}

/// The person stopped `session`, or its work was kept or discarded: its
/// runs stop with it, and nobody is told.
pub(crate) fn session_stopped(core: &Core, session: &SessionId) {
    let ids: Vec<String> = {
        let mut state = core.long_run_state().lock();
        state
            .runs
            .iter_mut()
            .filter(|(_, run)| &run.session == session)
            .map(|(id, run)| {
                run.quiet = true;
                id.clone()
            })
            .collect()
    };
    for id in ids {
        core.long_runs().stop(&id);
    }
}

/// `agents.background_output` for a run of `session`; `None` when `job` is
/// none of its runs.
pub(super) fn output(
    core: &Core,
    session: &SessionId,
    job: &str,
) -> Option<Result<BackgroundOutput>> {
    let log = {
        let state = core.long_run_state().lock();
        let run = state.runs.get(job).filter(|r| &r.session == session)?;
        run.log.clone()
    };
    Some(
        core.long_runs()
            .tail(&log, TAIL_BYTES)
            .map(|(output, truncated)| BackgroundOutput { output, truncated }),
    )
}

/// `agents.stop_background` for a run of `session`; `false` when `job` is
/// none of its runs.
pub(super) fn stop(core: &Core, session: &SessionId, job: &str) -> bool {
    let known = core
        .long_run_state()
        .lock()
        .runs
        .get(job)
        .is_some_and(|r| &r.session == session);
    if known {
        core.long_runs().stop(job);
    }
    known
}

fn bad(message: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, message)
}

fn conflict(message: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::Conflict, message)
}

fn forbidden(message: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::Forbidden, message)
}

fn unavailable(message: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::Unavailable, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::team::Pace;

    #[test]
    fn only_a_passed_run_outside_max_is_cut_to_its_summary() {
        assert_eq!(tail_bytes(Some(0), Pace::Standard), PASSED_TAIL_BYTES);
        assert_eq!(tail_bytes(Some(0), Pace::Economy), PASSED_TAIL_BYTES);
        assert_eq!(tail_bytes(Some(0), Pace::Max), TAIL_BYTES);
        assert_eq!(tail_bytes(Some(0), Pace::Ultra), TAIL_BYTES);
        assert_eq!(tail_bytes(Some(0), Pace::Lite), PASSED_TAIL_BYTES);
        assert_eq!(tail_bytes(Some(1), Pace::Economy), TAIL_BYTES);
        assert_eq!(tail_bytes(None, Pace::Standard), TAIL_BYTES);
    }
}
