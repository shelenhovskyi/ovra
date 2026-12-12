//! Agent sessions: the registry, their transcripts and the [`AgentHost`]
//! runtimes report through. Runtimes themselves live behind
//! [`AgentRuntime`](crate::services::AgentRuntime).

pub(crate) mod access;
pub(crate) mod accounts;
mod answer;
mod app_reload;
mod app_screens;
mod aside;
pub(crate) mod background;
mod blocked;
pub(crate) use blocked::approved_once;
pub(crate) mod claude_deny;
pub(crate) mod claude_dirs;
mod crossing;
pub(crate) mod debug;
pub(crate) mod edit;
mod edits;
mod from_code;
mod from_terminal;
pub(crate) mod grants;
mod history;
mod keys;
mod kind_words;
mod level;
pub(crate) mod long_runs;
mod naming;
mod net;
pub(crate) mod no_fable;
mod opens_page;
mod permissions;
mod pictures;
mod plan;
pub(crate) mod plan_wait;
pub(crate) mod profile;
mod prompts;
mod queue;
pub(crate) mod reactions;
pub(crate) mod relaunch;
mod requests;
mod rewind;
mod screen;
pub(crate) mod sleep;
mod state;
pub(crate) mod stuck;
pub(crate) mod term_tools;
mod terminal;
mod transcript;
mod usage;
pub(crate) mod walls;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::Core;
use crate::orchestration::Written;
use crate::orchestration::direct::Direct;
use crate::policy::offer::Offer;
use crate::protocol::agents::SandboxReport;
use crate::protocol::agents::{
    AgentKind, AgentMessage, AgentModel, AgentStatus, AgentsEvent, BackgroundJob, Billing,
    MessageFrom, SessionId, SessionInfo, SessionMode, ToolCall, ToolKind,
};
use crate::protocol::audit::{AuditEvent, DecidedBy};
use crate::protocol::levels::{Level, LevelBy, LevelPick};
use crate::protocol::permissions::{
    Decision, PermissionAnswer, PermissionId, PermissionReason, PermissionRequest, PermissionsEvent,
};
use crate::protocol::policy::{AccessLevel, PolicyAction};
use crate::protocol::projects::ProjectId;
use crate::protocol::secrets::SecretInfo;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{
    AgentImage, AgentRuntime, AgentSpec, EventSink, IdeTools, NetProxy, ProfileNetwork,
    RunningAgent, SessionStore, StoredSession, ToolCaller, ToolRole, Worktrees,
};

pub(crate) use answer::ask as answer_once;
pub(crate) use answer::over as answer_over;
pub(crate) use answer::{branch as coordinator_branch, converse as coordinator_converse};
pub(crate) use app_screens::SCREEN_KIND;
pub(crate) use permissions::Permissions;
pub(crate) use requests::{
    AGENTS_IN_FOLDER, Ctx, INTERRUPTED_NOTE, NewSession, Parts, agents as handle_agents,
    can_plan_first, check_model, check_text, no_working_sandbox, not_read_only,
    permissions as handle_permissions, profile, resume, sees_images, send, start, start_queued,
    stop, stop_by_lead, stop_project, trust, wrote_to_agent,
};
pub(crate) use transcript::MAX_TEXT_BYTES;
pub(crate) use usage::plan as plan_usage;

/// `agents.queue` from Ovra on the person's behalf: `parts` wait for the
/// running turn, or go now to an idle session. Refused for a session in a
/// terminal, which takes messages only from the person's own typing.
pub(crate) fn queue_parts(
    ctx: &Ctx<'_>,
    session: &SessionId,
    parts: Parts,
) -> Result<(), ProtocolError> {
    if ctx.sessions.find(session, |s| s.info().terminal)? {
        return Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "this session runs in a terminal: type the message on its screen",
        ));
    }
    queue::queue(ctx, session, parts, Vec::new(), Written::now(false))
}

/// The model, effort and context `info` asks for.
pub(crate) fn level_of(info: &SessionInfo) -> Level {
    Level {
        model: info.model,
        effort: info.effort,
        context: info.context_size,
    }
}
use transcript::Transcript;

/// What a rule (or a level) decided about a call, and by which rule;
/// `None` when nothing did.
type Decided = Option<(PolicyAction, String)>;

/// The rule the audit log names when a policy could not be read.
const UNREADABLE_POLICY: &str = "the policy could not be read";

/// Ended sessions kept per project, with their transcripts; older ones are
/// forgotten when a new session starts. History reaches back this far.
const MAX_ENDED_PER_PROJECT: usize = 50;

/// Up to `room` of `id`'s messages from the store, the last before message
/// number `before` (the first that memory keeps), oldest first.
fn older(store: &dyn SessionStore, id: &SessionId, before: u64, room: usize) -> Vec<AgentMessage> {
    let stored = before.saturating_sub(1);
    let take = usize::try_from(stored).unwrap_or(usize::MAX).min(room);
    if take == 0 {
        return Vec::new();
    }
    store
        .messages(id, stored - take as u64, take)
        .unwrap_or_default()
}

/// `messages` with their tool calls' shared terms, for calls saved before
/// transcripts carried them.
fn with_calls(
    runtime: &dyn AgentRuntime,
    agent: AgentKind,
    messages: Vec<AgentMessage>,
) -> Vec<AgentMessage> {
    messages
        .into_iter()
        .map(|m| transcript::with_call(m, |name, input| runtime.tool_call(agent, name, input)))
        .collect()
}

/// A loaded transcript's end, `end`, reaching back to its latest turn's
/// start, which the turn logic reads: older messages from the store until
/// a message to the agent, or [`transcript::MAX_MESSAGES`] in all. `total`
/// counts the store's messages.
fn from_latest_turn(
    store: &dyn SessionStore,
    id: &SessionId,
    end: Vec<AgentMessage>,
    total: u64,
) -> Vec<AgentMessage> {
    let asks = |m: &AgentMessage| matches!(m, AgentMessage::UserText { .. });
    let mut all = end;
    let mut first = (total + 1).saturating_sub(all.len() as u64).max(1);
    while !all.iter().any(asks) && first > 1 && all.len() < transcript::MAX_MESSAGES {
        let room = (transcript::MAX_MESSAGES - all.len()).min(transcript::KEPT);
        let mut page = older(store, id, first, room);
        if page.is_empty() {
            break;
        }
        first -= page.len() as u64;
        page.append(&mut all);
        all = page;
    }
    all
}

/// Unix time in milliseconds; 0 for a clock before 1970.
pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// `message` with the time Ovra got it, if it is text that the conversation shows a time for and has none yet.
fn stamped(mut message: AgentMessage, now: u64) -> AgentMessage {
    if let AgentMessage::UserText { at_ms, .. } | AgentMessage::AssistantText { at_ms, .. } =
        &mut message
    {
        at_ms.get_or_insert(now);
    }
    message
}

/// `message` without the time Ovra got it: what another agent reads, and what tests compare.
pub(crate) fn untimed(mut message: AgentMessage) -> AgentMessage {
    if let AgentMessage::UserText { at_ms, .. } | AgentMessage::AssistantText { at_ms, .. } =
        &mut message
    {
        *at_ms = None;
    }
    message
}

/// Held while the agent settings are read, changed and written back, so
/// that writers (requests, limits, the schedules' clock) never lose each
/// other's changes. Nothing written if `f` fails.
pub(crate) fn change_settings<T>(
    store: &dyn crate::services::ProjectStore,
    f: impl FnOnce(&mut crate::protocol::agents::AgentSettings) -> Result<T, ProtocolError>,
) -> Result<T, ProtocolError> {
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = lock(&WRITING);
    let mut settings = store.agent_settings()?;
    let out = f(&mut settings)?;
    store.set_agent_settings(settings)?;
    Ok(out)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug)]
struct Session {
    info: SessionInfo,
    transcript: Transcript,
    process: Option<Arc<dyn RunningAgent>>,
    /// Set by `agents.stop`: the session takes no more messages and its
    /// agent may no longer ask for permissions.
    stopping: bool,
    /// The task's lead made this stop (`stop_agent`) and nobody else
    /// stopped it since: the lead may go on with it. Any other stop, and a
    /// restart, clears it; in this run of Ovra only, so after a restart
    /// a stop counts as the person's.
    stopped_by_lead: bool,
    /// The agent's own id for the conversation, which `agents.resume` needs.
    agent_session: Option<String>,
    /// How this run started it; `None` for a session loaded from the store.
    launch: Option<Launch>,
    /// Whether this run loads the project's own agent settings.
    trusted: bool,
    /// Counts the runs of this session: a resume starts the next one.
    run: u64,
    /// The network of this run's agent: its browser goes through the same
    /// netproxy.
    network: Option<ProfileNetwork>,
    /// The first message of a `queued` or `preparing` session, until it
    /// starts.
    queued: Option<Parts>,
    /// The pid of this run's agent process, as the runtime reported it.
    pid: Option<u32>,
    /// The images of its first message, until its agent starts.
    images: Vec<AgentImage>,
    /// The person's answers about keys, by name, for this session's runs
    /// (`docs/specs/secrets-consent.md`): `true` allowed.
    keys: std::collections::HashMap<SecretInfo, bool>,
    /// What the person queued for after the running turn.
    later: queue::Later,
    /// Whether its current turn looks stuck.
    watch: stuck::Watch,
    /// What it is doing now.
    doing: state::Doing,
    /// What this run's agent was started with, without its first message:
    /// a side question branches from it (`docs/specs/side-questions.md`).
    spec: Option<AgentSpec>,
    /// The keys this run's agent got as variables (no values): its own
    /// commands outside the sandbox get those keys only.
    key_names: Vec<requests::KeyVariable>,
    /// The folders the person's Claude settings add to this run
    /// ([`claude_dirs`]), placed against the wall when a call is decided.
    claude_dirs: Vec<claude_dirs::Added>,
    /// Set while a side question is answered; a stop wakes it, which ends
    /// the question and its process.
    aside: Option<Arc<tokio::sync::Notify>>,
    /// Ovra asked the agent to name it (`naming`), in this run of Ovra.
    asked_name: bool,
    /// `NewSession::about`, what `naming` names it by besides its first
    /// message; in this run of Ovra.
    about: Option<String>,
    /// What a session in a terminal showed; empty for the others.
    screen: screen::Screen,
    /// The assistant text streamed since its last complete message: kept
    /// in the transcript when the person stops the turn mid-sentence.
    partial: String,
    /// How many pieces of text it streamed (`agents.text_delta`'s `seq`).
    partial_seq: u64,
    /// Why Ovra stopped a program of the running tool call
    /// (`resources::prompting`), or that the call wrote to another agent
    /// in another language than the person's (`wrote_to_agent`), for the
    /// agent once the call ends.
    stopped_note: Option<String>,
    /// Folders Ovra asked the person to let this session's task use, in
    /// this run of Ovra (`crossing`): each is asked once.
    asked_folders: Vec<crate::protocol::agents::BoundaryGrant>,
    /// The latest calls the hook left to Claude's auto mode, by tool use
    /// id, so a call it stops can be put to the person (`blocked`).
    classified: std::collections::VecDeque<(String, ToolRequest)>,
    /// Commands of Ovra tool calls (`run_long`, `term_open`, ...) the CLI
    /// asked about in auto mode instead of letting its classifier pass
    /// them (`prompted`): the person decides each such command.
    prompted: std::collections::VecDeque<String>,
    /// Actions Ovra asked the person to run once, in this run of Ovra
    /// (`blocked`): each is asked once.
    asked_once: Vec<String>,
    /// Steps of Ovra's own tools the person ran once and the agent has not
    /// taken again yet, as (step, action) (`blocked::own_action`): it takes
    /// each with the words the person saw.
    approved_once: Vec<(String, String)>,
    /// Its turn ended while work it left in the background ran: what a
    /// finished turn sets off (the coordinator hears, the review opens) waits
    /// until that work ends too (`background`).
    idle_deferred: bool,
    /// Turns tried again in a row after a passing failure of the service
    /// (`plan_wait`); a turn that ends without an error starts over.
    error_retries: u8,
    /// Its current turn reported an error.
    turn_error: bool,
    /// Background work its last process took with it, for the next run.
    cut: background::Cut,
    /// Background work its agent may have forgotten (`background`).
    lingering: background::Lingering,
    /// Ovra's long runs for it that have not ended (`long_runs`).
    long_runs: Vec<BackgroundJob>,
    /// The runtime said Claude's auto mode decides this run's calls
    /// (ADR 0032); until it does, Auto decides as Full access.
    auto_mode: bool,
    /// A sandbox held one of its runs since Ovra started: what it changed
    /// then counts as a sandboxed agent's (`review`), at any level since.
    sandboxed_once: bool,
    /// Its new access level needs another launch (`relaunch`).
    relaunch: relaunch::Relaunch,
    /// The person's reactions it has not heard of yet (`reactions`).
    reacted: reactions::Waiting,
    /// Its process while it waits long for its next message (`sleep`).
    sleep: sleep::Sleep,
}

/// A session that has not ended, as the resource monitor sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Running {
    pub(crate) id: SessionId,
    pub(crate) project: ProjectId,
    pub(crate) mode: SessionMode,
    pub(crate) cwd: Option<PathBuf>,
    pub(crate) pid: Option<u32>,
    pub(crate) queued: bool,
    /// Its agent works on a turn through Ovra (not in a terminal, not
    /// waiting for an approval).
    pub(crate) working: bool,
}

/// Where a session works and which IDE tools it gets; kept to resume it the
/// same way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Launch {
    pub(crate) cwd: PathBuf,
    pub(crate) tools: Option<ToolRole>,
}

/// Every session kept, in start order: this run's and those loaded from the
/// [`SessionStore`]. Store failures do not stop sessions; they are only not
/// kept.
#[derive(Debug)]
pub(crate) struct Sessions {
    list: Mutex<Vec<Session>>,
    store: Arc<dyn SessionStore>,
    started: Mutex<u64>,
    pub(crate) permissions: Permissions,
    ide: Mutex<Option<IdeLink>>,
    /// Direct sessions' baselines and which files are their agents'.
    pub(crate) direct: Direct,
    /// Each running session's network goes through its proxy here; without
    /// one, sessions' network is open.
    net: Option<Arc<dyn NetProxy>>,
    /// Held while a project's allowlist is stored and passed to proxies,
    /// so that running proxies end with the stored list.
    allowlists: Mutex<()>,
    /// One question at a time per session and key: requests that would
    /// carry the key meanwhile wait for its answer.
    asking_keys: keys::Asking,
    /// Whether a loop looks for silent sessions ([`stuck::wake`]).
    silence_watch: Mutex<bool>,
    /// Held while a conversation from a terminal is taken in
    /// (`from_terminal::take`).
    taking: tokio::sync::Mutex<()>,
    /// Sessions this load found cut off in the middle of their work, oldest
    /// first: Ovra's last run ended under them, not an earlier one
    /// ([`Self::take_cut_at_load`]).
    cut_at_load: Mutex<Vec<SessionId>>,
    /// Whether an account's sign-in runs (`agents.sign_in`): one at a
    /// time, as they share the sandbox's sign-in folder.
    pub(crate) signing_in: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Gives tool calls read from the store their shared terms
    /// ([`transcript::with_call`]).
    runtime: Arc<dyn AgentRuntime>,
}

/// Where sessions' IDE tool calls go; set once when the core is built.
#[derive(Debug)]
struct IdeLink {
    tools: Arc<dyn IdeTools>,
    core: crate::core::WeakCore,
}

impl Sessions {
    /// Loads the kept sessions. Those that ran when the core last quit have
    /// no process any more, so they show as stopped. Tool calls saved
    /// before transcripts carried their shared terms get them from
    /// `runtime`.
    pub(crate) fn new(
        store: Arc<dyn SessionStore>,
        worktrees: Arc<dyn Worktrees>,
        net: Option<Arc<dyn NetProxy>>,
        runtime: Arc<dyn AgentRuntime>,
    ) -> Self {
        let mut started = 0;
        let mut list = Vec::new();
        let mut cut_at_load = Vec::new();
        let direct = Direct::new(worktrees, store.clone());
        // Only each transcript's end: the rest is read when asked for.
        for (stored, messages) in store.load(transcript::KEPT).unwrap_or_default() {
            let number = stored
                .info
                .id
                .0
                .strip_prefix('s')
                .and_then(|n| n.parse().ok());
            started = started.max(number.unwrap_or(0));
            let total = store.count(&stored.info.id).unwrap_or(0);
            let messages = from_latest_turn(store.as_ref(), &stored.info.id, messages, total);
            let messages = with_calls(runtime.as_ref(), stored.info.agent, messages);
            let numbered = direct.last_turn(&stored.info.id);
            let mut session = Session {
                transcript: Transcript::restore(
                    messages,
                    total,
                    stored.info.usage.clone(),
                    numbered,
                ),
                info: stored.info,
                process: None,
                stopping: false,
                stopped_by_lead: false,
                agent_session: stored.agent_session,
                launch: None,
                trusted: false,
                run: 0,
                network: None,
                queued: None,
                pid: None,
                images: Vec::new(),
                keys: Default::default(),
                later: queue::Later::default(),
                watch: stuck::Watch::default(),
                doing: state::Doing::default(),
                idle_deferred: false,
                error_retries: 0,
                turn_error: false,
                cut: background::Cut::default(),
                lingering: background::Lingering::default(),
                sleep: sleep::Sleep::default(),
                long_runs: Vec::new(),
                auto_mode: false,
                sandboxed_once: false,
                relaunch: relaunch::Relaunch::default(),
                reacted: reactions::Waiting::default(),
                spec: None,
                key_names: Vec::new(),
                claude_dirs: Vec::new(),
                aside: None,
                asked_name: false,
                about: None,
                screen: screen::Screen::default(),
                partial: String::new(),
                partial_seq: 0,
                stopped_note: None,
                asked_folders: Vec::new(),
                classified: std::collections::VecDeque::new(),
                prompted: std::collections::VecDeque::new(),
                asked_once: Vec::new(),
                approved_once: Vec::new(),
            };
            // What a go-back restored is kept with the checkpoints, if it
            // still can be undone.
            // So is a go-back that set the conversation back and waits for
            // the next run (`docs/specs/rewind.md`).
            session.info.can_undo_go_back = direct.can_undo_go_back(&session.info.id)
                || rewind::pending(&session.transcript.messages()).is_some();
            session.info.stuck = None;
            // Waiting for the plan's limit needs a running Ovra: such a
            // session is offered to continue like one cut off.
            let waited = session.info.plan_wait_ms.take().is_some();
            session.info.wait_retry = false;
            // The work it left in the background ended with Ovra, long runs
            // too, also an ended session's: nothing runs for it now.
            let cut = session.cut.quit(&mut session.info.background);
            if !session.info.status.is_ended() {
                // Its turn waited for that work, so it was cut off too.
                // Cut off in the middle of its work: it can go on from there.
                session.info.interrupted = (waited
                    || cut
                    || matches!(
                        session.info.status,
                        AgentStatus::Starting
                            | AgentStatus::Working
                            | AgentStatus::WaitingForApproval
                    ))
                    && session.agent_session.is_some();
                // A finished turn stays finished: only Ovra's quit stopped it.
                session.info.idle_at_quit = session.info.status == AgentStatus::Idle
                    && !session.info.interrupted
                    && !session.info.turn_stopped;
                if session.info.interrupted {
                    cut_at_load.push(session.info.id.clone());
                }
                session.info.status = AgentStatus::Stopped;
                // It stopped with Ovra: the last sign of it is the nearest.
                session.info.status_since_ms = session.info.active_ms;
                let _ = store.save(&session.stored());
            } else if cut {
                let _ = store.save(&session.stored());
            }
            list.push(session);
        }
        direct.keep_only(|id| {
            list.iter()
                .any(|s: &Session| &s.info.id == id && s.info.mode == SessionMode::Direct)
        });
        Self {
            list: Mutex::new(list),
            store,
            started: Mutex::new(started),
            permissions: Permissions::default(),
            ide: Mutex::new(None),
            direct,
            net,
            allowlists: Mutex::new(()),
            signing_in: std::sync::Arc::default(),
            runtime,
            asking_keys: Mutex::default(),
            silence_watch: Mutex::new(false),
            taking: tokio::sync::Mutex::new(()),
            cut_at_load: Mutex::new(cut_at_load),
        }
    }

    /// The sessions this load found cut off in the middle of their work,
    /// once: those an earlier run left cut off are not among them.
    pub(crate) fn take_cut_at_load(&self) -> Vec<SessionId> {
        std::mem::take(&mut *lock(&self.cut_at_load))
    }

    pub(crate) fn link_ide(&self, tools: Arc<dyn IdeTools>, core: crate::core::WeakCore) {
        *lock(&self.ide) = Some(IdeLink { tools, core });
    }

    /// The core these sessions belong to, while it exists.
    pub(crate) fn core(&self) -> Option<crate::Core> {
        lock(&self.ide).as_ref()?.core.upgrade()
    }

    pub(crate) fn next_id(&self) -> SessionId {
        let mut started = lock(&self.started);
        *started += 1;
        SessionId(format!("s{started}"))
    }

    /// Adds a session that works in `launch`; `queued`: the first message
    /// of a session that waits for a place; `images`: its first message's.
    pub(crate) fn insert(
        &self,
        info: SessionInfo,
        launch: Launch,
        queued: Option<Parts>,
        images: Vec<AgentImage>,
    ) {
        let mut list = lock(&self.list);
        let project = info.project.clone();
        let session = Session {
            info,
            transcript: Transcript::new(),
            process: None,
            stopping: false,
            stopped_by_lead: false,
            agent_session: None,
            launch: Some(launch),
            trusted: false,
            run: 0,
            network: None,
            queued,
            pid: None,
            images,
            keys: Default::default(),
            later: queue::Later::default(),
            watch: stuck::Watch::default(),
            doing: state::Doing::default(),
            idle_deferred: false,
            error_retries: 0,
            turn_error: false,
            cut: background::Cut::default(),
            lingering: background::Lingering::default(),
            sleep: sleep::Sleep::default(),
            long_runs: Vec::new(),
            auto_mode: false,
            sandboxed_once: false,
            relaunch: relaunch::Relaunch::default(),
            reacted: reactions::Waiting::default(),
            spec: None,
            key_names: Vec::new(),
            claude_dirs: Vec::new(),
            aside: None,
            asked_name: false,
            about: None,
            screen: screen::Screen::default(),
            partial: String::new(),
            partial_seq: 0,
            stopped_note: None,
            asked_folders: Vec::new(),
            classified: std::collections::VecDeque::new(),
            prompted: std::collections::VecDeque::new(),
            asked_once: Vec::new(),
            approved_once: Vec::new(),
        };
        let _ = self.store.save(&session.stored());
        list.push(session);
        let ended = |s: &Session| s.info.project == project && s.info.status.is_ended();
        let mut extra = list
            .iter()
            .filter(|s| ended(s))
            .count()
            .saturating_sub(MAX_ENDED_PER_PROJECT);
        list.retain(|s| {
            let forget = extra > 0 && ended(s);
            if forget {
                extra -= 1;
                let _ = self.store.remove(&s.info.id);
            }
            !forget
        });
        drop(list);
        if let Some(core) = self.core() {
            crate::power::sessions_changed(&core);
            crate::update::sessions_changed(&core);
        }
    }

    /// `agents.history` over the kept sessions of the projects in `names`.
    pub(crate) fn history(
        &self,
        query: &str,
        project: Option<&ProjectId>,
        names: &std::collections::BTreeMap<ProjectId, String>,
    ) -> Vec<crate::protocol::agents::HistoryEntry> {
        let list = lock(&self.list);
        let candidates: Vec<SessionInfo> = list.iter().map(Session::info).collect();
        drop(list);
        // One session's texts at a time, from the store: memory keeps only
        // each transcript's end, and the store reads texts without the
        // tool output around them.
        let texts = |info: &SessionInfo| {
            let skip = self.store.count(&info.id).unwrap_or(0);
            let skip = skip.saturating_sub(transcript::MAX_MESSAGES as u64);
            let mut texts = self
                .store
                .texts(&info.id, skip, transcript::MAX_MESSAGES)
                .unwrap_or_default();
            if texts.is_empty() {
                // A store that keeps nothing: what memory has.
                texts = self.find(&info.id, |s| s.transcript()).unwrap_or_default();
            }
            texts
        };
        history::search(candidates, texts, query, project, names)
    }

    /// What each of `ids` has written of its current message so far;
    /// sessions it does not know are left out.
    pub(crate) fn written(&self, ids: &[SessionId]) -> Vec<crate::protocol::agents::WrittenSoFar> {
        lock(&self.list)
            .iter()
            .filter(|s| ids.contains(&s.info.id))
            .map(|s| crate::protocol::agents::WrittenSoFar {
                session: s.info.id.clone(),
                text: s.partial.clone(),
                seq: s.partial_seq,
            })
            .collect()
    }

    pub(crate) fn list(&self, project: &ProjectId) -> Vec<SessionInfo> {
        lock(&self.list)
            .iter()
            .filter(|s| &s.info.project == project)
            .map(Session::info)
            .collect()
    }

    /// The process of some running session of `agent`, the newest first.
    /// The newest running session of `agent` with the account `account`
    /// ([`DEFAULT_ACCOUNT`](crate::protocol::agents::DEFAULT_ACCOUNT) for
    /// the built-in one).
    pub(crate) fn running_with(
        &self,
        agent: AgentKind,
        account: &str,
    ) -> Option<Arc<dyn RunningAgent>> {
        let default = crate::protocol::agents::DEFAULT_ACCOUNT;
        lock(&self.list)
            .iter()
            .rev()
            .filter(|s| s.info.agent == agent && !s.stopping && !s.info.status.is_ended())
            .filter(|s| s.info.account.as_deref().unwrap_or(default) == account)
            .find_map(|s| s.process.clone())
    }

    pub(crate) fn find<T>(
        &self,
        id: &SessionId,
        f: impl FnOnce(&mut SessionView<'_>) -> T,
    ) -> Result<T, ProtocolError> {
        let mut list = lock(&self.list);
        let session = list.iter_mut().find(|s| &s.info.id == id).ok_or_else(|| {
            ProtocolError::new(ErrorCode::NotFound, format!("session {} not found", id.0))
        })?;
        Ok(f(&mut SessionView {
            session,
            permissions: &self.permissions,
            store: self.store.as_ref(),
            runtime: self.runtime.as_ref(),
        }))
    }

    /// `id`'s transcript, its last [`transcript::MAX_MESSAGES`] messages,
    /// and the number of the last one (`agents.transcript`). What memory no
    /// longer keeps is read from the store, outside the registry's lock:
    /// the store never changes a message once added.
    pub(crate) fn messages(
        &self,
        id: &SessionId,
    ) -> Result<(Vec<AgentMessage>, u64), ProtocolError> {
        let (kept, first, seq, agent) = self.find(id, |s| {
            let t = &s.session.transcript;
            (t.messages(), t.first_seq(), t.seq(), s.session.info.agent)
        })?;
        let room = transcript::MAX_MESSAGES - kept.len();
        let mut all = older(self.store.as_ref(), id, first, room);
        all = with_calls(self.runtime.as_ref(), agent, all);
        all.extend(kept);
        Ok((all, seq))
    }

    /// Makes a request taken for "Always allow" pending again, and says so
    /// anew, so a client that reloaded meanwhile still shows it. Under the
    /// sessions' lock: a request of a session that stopped or ended since
    /// it was taken, which the stop could not deny, is denied and resolved
    /// instead.
    pub(crate) fn put_back(&self, taken: permissions::Taken, sink: &EventSink) {
        let request = taken.request.clone();
        let list = lock(&self.list);
        let live = list
            .iter()
            .any(|s| s.info.id == request.session && !s.stopping && !s.info.status.is_ended());
        let pending = self.permissions.put_back(taken, live);
        drop(list);
        if pending {
            sink.emit(PermissionsEvent::Requested(Box::new(request)));
        } else {
            sink.emit(PermissionsEvent::Resolved {
                id: request.id,
                decision: Decision::Deny,
            });
        }
    }

    /// Whether a session that writes the main checkout of `project` runs or
    /// waits to: a direct session other than a coordinator, which only
    /// reads, and other than `besides`.
    pub(crate) fn direct_writer(&self, project: &ProjectId, besides: Option<&SessionId>) -> bool {
        // An idle one being stopped runs no turn: it already gave the folder up.
        self.writes_main(project, besides)
            .iter()
            .any(|(_, idle, stopping)| !(*idle && *stopping))
    }

    /// The other sessions of `project` that write in its main checkout and
    /// wait idle for a message: a new one there may stop them
    /// (`requests::free_folder`).
    pub(crate) fn idle_writers(
        &self,
        project: &ProjectId,
        besides: Option<&SessionId>,
    ) -> Vec<SessionId> {
        self.writes_main(project, besides)
            .into_iter()
            .filter(|(_, idle, stopping)| *idle && !*stopping)
            .map(|(id, _, _)| id)
            .collect()
    }

    /// The live sessions of `project` but `besides` that write in its main
    /// checkout: each with whether it is idle and whether it is stopping.
    fn writes_main(
        &self,
        project: &ProjectId,
        besides: Option<&SessionId>,
    ) -> Vec<(SessionId, bool, bool)> {
        lock(&self.list)
            .iter()
            .filter(|s| {
                !s.info.status.is_ended()
                    && Some(&s.info.id) != besides
                    && &s.info.project == project
                    && s.info.mode == SessionMode::Direct
                    && s.launch.as_ref().and_then(|l| l.tools) != Some(ToolRole::Coordinator)
            })
            .map(|s| (s.info.id.clone(), !s.busy(), s.stopping))
            .collect()
    }

    /// Whether any session of any project is queued, starting, working or
    /// waiting for a person: what keeps the computer awake.
    pub(crate) fn any_working(&self) -> bool {
        lock(&self.list)
            .iter()
            .any(|s| !s.info.status.is_ended() && s.busy())
    }

    /// How many sessions work on a turn now, and how many more only run
    /// work they left in the background: what quitting Ovra would stop.
    /// Queued ones start again after a restart, so they do not count.
    pub(crate) fn at_work(&self) -> (usize, usize) {
        let list = lock(&self.list);
        let live = || {
            list.iter()
                .filter(|s| !s.info.status.is_ended() && s.info.status != AgentStatus::Queued)
        };
        let working = live()
            .filter(|s| s.info.status != AgentStatus::Idle)
            .count();
        let background = live()
            .filter(|s| s.info.status == AgentStatus::Idle && s.works_in_background())
            .count();
        (working, background)
    }

    /// Sessions of `project` that have not ended, with their state and
    /// which IDE tools they have.
    pub(crate) fn active(
        &self,
        project: &ProjectId,
    ) -> Vec<(SessionId, AgentStatus, Option<ToolRole>, SessionMode)> {
        lock(&self.list)
            .iter()
            .filter(|s| &s.info.project == project && !s.info.status.is_ended())
            .map(|s| {
                let role = s.launch.as_ref().and_then(|l| l.tools);
                (s.info.id.clone(), s.info.status.clone(), role, s.info.mode)
            })
            .collect()
    }

    /// Every project with a session that has not ended.
    pub(crate) fn active_projects(&self) -> std::collections::BTreeSet<ProjectId> {
        lock(&self.list)
            .iter()
            .filter(|s| !s.info.status.is_ended())
            .map(|s| s.info.project.clone())
            .collect()
    }

    /// Whether any session has not ended.
    pub(crate) fn not_ended_any(&self) -> bool {
        lock(&self.list).iter().any(|s| !s.info.status.is_ended())
    }

    /// Every session that has not ended, of every project, for the
    /// resource monitor.
    pub(crate) fn not_ended(&self) -> Vec<Running> {
        lock(&self.list)
            .iter()
            .filter(|s| !s.info.status.is_ended())
            .map(|s| Running {
                id: s.info.id.clone(),
                project: s.info.project.clone(),
                mode: s.info.mode,
                cwd: s.launch.as_ref().map(|l| l.cwd.clone()),
                pid: s.pid,
                queued: s.info.status == AgentStatus::Queued,
                working: s.info.status == AgentStatus::Working && !s.info.terminal,
            })
            .collect()
    }

    /// Moves the session `id` between `queued` and `preparing` (`to`),
    /// keeping its first message, without telling anyone yet. False if it
    /// is in neither state.
    pub(crate) fn wait(&self, id: &SessionId, to: AgentStatus) -> bool {
        let mut list = lock(&self.list);
        let Some(session) = list.iter_mut().find(|s| &s.info.id == id) else {
            return false;
        };
        let waiting = |s: &AgentStatus| matches!(s, AgentStatus::Queued | AgentStatus::Preparing);
        if !waiting(&session.info.status) || !waiting(&to) {
            return false;
        }
        session.info.status = to;
        session.info.status_since_ms = Some(now_ms());
        let _ = self.store.save(&session.stored());
        true
    }

    /// Moves the `queued` or `preparing` session `id` to `starting`,
    /// without telling anyone yet, and hands over its first message.
    pub(crate) fn take_waiting(&self, id: &SessionId) -> Option<Parts> {
        let mut list = lock(&self.list);
        let session = list.iter_mut().find(|s| {
            &s.info.id == id
                && matches!(s.info.status, AgentStatus::Queued | AgentStatus::Preparing)
        })?;
        session.info.status = AgentStatus::Starting;
        session.info.status_since_ms = Some(now_ms());
        let _ = self.store.save(&session.stored());
        Some(session.queued.take().unwrap_or_default())
    }

    /// Soon takes the snapshots of the turn edges `id` reported
    /// ([`Direct::turn_started`]), so that they show the tree as it was
    /// then. Needs no runtime: the next look at the session takes them.
    pub(crate) fn record_turns(self: &Arc<Self>, id: &SessionId) {
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            let (sessions, id) = (self.clone(), id.clone());
            runtime.spawn(async move { sessions.direct.catch_up(&id).await });
        }
    }

    /// Marks working sessions that showed nothing for [`stuck::SILENT`]:
    /// answers those whose hint changed, and when to look again (`None`:
    /// no session works).
    pub(crate) fn silence(
        &self,
        now: tokio::time::Instant,
    ) -> (
        Vec<(SessionId, stuck::Change)>,
        Option<tokio::time::Instant>,
    ) {
        let mut changed = Vec::new();
        let mut next: Option<tokio::time::Instant> = None;
        let mut working = false;
        for s in lock(&self.list).iter_mut() {
            if s.info.status != AgentStatus::Working {
                continue;
            }
            working = true;
            if let Some(due) = s.watch.silence(now) {
                next = Some(next.map_or(due, |n| n.min(due)));
            }
            if let Some(stuck) = s.watch.changed() {
                changed.push((s.info.id.clone(), stuck));
            }
        }
        // A silent session still works: look again when it may have
        // spoken, so the watch stops once nothing works.
        if working && next.is_none() {
            next = Some(now + stuck::SILENT);
        }
        (changed, next)
    }

    /// `agents.status` for the session `id` moving to `status`
    /// ([`SessionView::told`]); `None` if it is not kept.
    pub(crate) fn told(&self, id: &SessionId, status: AgentStatus) -> Option<AgentsEvent> {
        self.find(id, |s| s.told(status)).ok()
    }

    /// Sessions of `project` that have not ended.
    pub(crate) fn running(&self, project: &ProjectId) -> Vec<SessionId> {
        lock(&self.list)
            .iter()
            .filter(|s| &s.info.project == project && !s.info.status.is_ended())
            .map(|s| s.info.id.clone())
            .collect()
    }
}

impl Session {
    /// Not idle: a turn runs or waits to, or work it left in the
    /// background runs (a watch is no work: it only waits).
    fn busy(&self) -> bool {
        self.info.status != AgentStatus::Idle || self.works_in_background()
    }

    /// Work it left in the background runs, besides watches.
    fn works_in_background(&self) -> bool {
        self.info.background.iter().any(|j| j.kind.works())
    }

    fn info(&self) -> SessionInfo {
        let ended = self.info.status.is_ended();
        SessionInfo {
            usage: self.transcript.usage().clone(),
            resumable: ended && self.agent_session.is_some(),
            queue: self.later.shown(),
            stuck: if ended {
                None
            } else {
                self.watch.hint().map(Box::new)
            },
            activity: self.doing.now(&self.info.status),
            ..self.info.clone()
        }
    }

    fn stored(&self) -> StoredSession {
        StoredSession {
            // The queue is not kept across restarts.
            info: SessionInfo {
                queue: Vec::new(),
                activity: None,
                ..self.info()
            },
            agent_session: self.agent_session.clone(),
        }
    }
}

/// Access to one session while the registry is locked. Lock order: the
/// registry, then the permission requests or the store.
pub(crate) struct SessionView<'a> {
    session: &'a mut Session,
    permissions: &'a Permissions,
    store: &'a dyn SessionStore,
    runtime: &'a dyn AgentRuntime,
}

impl SessionView<'_> {
    pub(crate) fn info(&self) -> SessionInfo {
        self.session.info()
    }
    /// Takes the web from a research session that got other people's text
    /// (ADR 0013): the core refuses its web tools from now on, whatever
    /// its runtime still offers, and a resume starts it without them.
    pub(crate) fn drop_web(&mut self) {
        if self.session.info.mode == SessionMode::Research && !self.session.info.no_web {
            self.session.info.no_web = true;
            self.save();
        }
    }
    pub(crate) fn status(&self) -> &AgentStatus {
        &self.session.info.status
    }
    /// The transcript's end that memory keeps: at least the latest turn
    /// whole. [`Self::all_messages`] or [`Sessions::messages`] reads all.
    pub(crate) fn transcript(&self) -> Vec<AgentMessage> {
        self.session.transcript.messages()
    }
    /// The transcript's last [`transcript::MAX_MESSAGES`] messages, with
    /// what memory no longer keeps read from the store under the lock: for
    /// rare steps that need a message from any time.
    pub(crate) fn all_messages(&self) -> Vec<AgentMessage> {
        let t = &self.session.transcript;
        let kept = t.messages();
        let room = transcript::MAX_MESSAGES - kept.len();
        let mut all = older(self.store, &self.session.info.id, t.first_seq(), room);
        all = with_calls(self.runtime, self.session.info.agent, all);
        all.extend(kept);
        all
    }
    /// The first of the transcript's messages, oldest first, that `f`
    /// answers for, reading from the store what memory no longer keeps.
    pub(crate) fn first_message<T>(
        &self,
        mut f: impl FnMut(&AgentMessage) -> Option<T>,
    ) -> Option<T> {
        const PAGE: usize = 100;
        let t = &self.session.transcript;
        let mut skip = 0;
        while skip + 1 < t.first_seq() {
            let take = PAGE.min(usize::try_from(t.first_seq() - 1 - skip).unwrap_or(PAGE));
            let page = self
                .store
                .messages(&self.session.info.id, skip, take)
                .unwrap_or_default();
            if page.is_empty() {
                break;
            }
            if let Some(found) = page.iter().find_map(&mut f) {
                return Some(found);
            }
            skip += page.len() as u64;
        }
        t.kept().find_map(f)
    }
    /// The number of the last message in [`Self::transcript`].
    pub(crate) fn seq(&self) -> u64 {
        self.session.transcript.seq()
    }
    /// Adds a message and returns it as kept (long texts cut), with its number.
    pub(crate) fn push(&mut self, message: AgentMessage) -> (AgentMessage, u64) {
        match &message {
            AgentMessage::Interrupted => self.session.info.turn_stopped = true,
            AgentMessage::UserText { .. } => self.session.info.turn_stopped = false,
            _ => {}
        }
        if matches!(
            message,
            AgentMessage::AssistantText { parent: None, .. }
                | AgentMessage::TurnEnd { .. }
                | AgentMessage::Interrupted
                | AgentMessage::Error { .. }
                | AgentMessage::UserText { .. }
        ) {
            self.session.partial.clear();
        }
        let kept = self.session.transcript.push(stamped(message, now_ms()));
        self.session.watch.see(&kept);
        self.session.doing.see(&kept);
        // Kept with the session's next save: not a write per message.
        self.session.info.active_ms = Some(now_ms());
        let _ = self.store.append(&self.session.info.id, &kept);
        (kept, self.session.transcript.seq())
    }
    pub(super) fn save(&self) {
        let _ = self.store.save(&self.session.stored());
    }
    pub(crate) fn agent_session(&self) -> Option<String> {
        self.session.agent_session.clone()
    }
    pub(crate) fn launch(&self) -> Option<Launch> {
        self.session.launch.clone()
    }
    /// The person's answer about `key` in this session, if any: for this
    /// binding, so a key rebound since asks again.
    pub(crate) fn key_answer(&self, key: &SecretInfo) -> Option<bool> {
        self.session.keys.get(key).copied()
    }
    pub(crate) fn set_key_answer(&mut self, key: &SecretInfo, allowed: bool) {
        self.session.keys.insert(key.clone(), allowed);
    }
    pub(crate) fn set_launch(&mut self, launch: Launch) {
        // A research session only reads and a lead directs: neither is
        // spinning while its files stay as they were.
        let changes = self.session.info.mode != SessionMode::Research
            && launch.tools != Some(ToolRole::Coordinator);
        self.session.watch.changes_files(changes);
        self.session.launch = Some(launch);
    }
    pub(crate) fn network(&self) -> Option<ProfileNetwork> {
        self.session.network.clone()
    }
    fn set_network(&mut self, network: ProfileNetwork) {
        self.session.network = Some(network);
    }
    fn set_trusted(&mut self, trusted: bool) {
        self.session.trusted = trusted;
    }
    fn set_terminal(&mut self, terminal: bool) {
        self.session.info.terminal = terminal;
    }
    /// What this run's agent was started with ([`Session::spec`]).
    pub(crate) fn spec(&self) -> Option<AgentSpec> {
        self.session.spec.clone()
    }
    /// The keys this run's agent got as variables ([`Session::key_names`]).
    pub(crate) fn key_names(&self) -> Vec<requests::KeyVariable> {
        self.session.key_names.clone()
    }
    /// The folders Claude's settings add to this run ([`claude_dirs`]).
    pub(crate) fn claude_dirs(&self) -> Vec<claude_dirs::Added> {
        self.session.claude_dirs.clone()
    }
    pub(crate) fn set_spec(
        &mut self,
        spec: AgentSpec,
        key_names: Vec<requests::KeyVariable>,
        claude_dirs: Vec<claude_dirs::Added>,
    ) {
        self.session.spec = Some(spec);
        self.session.claude_dirs = claude_dirs;
        self.session.key_names = key_names;
        // A new run reports its permission mode again.
        self.session.auto_mode = false;
    }
    /// Whether Claude's auto mode decides this run's calls.
    pub(crate) fn auto_mode(&self) -> bool {
        self.session.auto_mode
    }
    /// Whether a sandbox held any of its runs (since Ovra started), or the
    /// current one when it was restored with that report.
    pub(crate) fn sandboxed_once(&self) -> bool {
        self.session.sandboxed_once || self.session.info.sandbox.is_some()
    }
    pub(crate) fn set_auto_mode(&mut self, on: bool) {
        self.session.auto_mode = on;
    }
    /// Its launch for a new access level, waiting or under way.
    pub(crate) fn relaunch(&mut self) -> &mut relaunch::Relaunch {
        &mut self.session.relaunch
    }
    /// Ovra stopped it to start it again at its new level: the stop is no
    /// news to its task.
    pub(crate) fn relaunching(&self) -> bool {
        self.session.relaunch.under_way()
    }
    /// Marks a side question as being answered and returns what a stop
    /// wakes; `None` if one already is.
    pub(crate) fn begin_aside(&mut self) -> Option<Arc<tokio::sync::Notify>> {
        if self.session.aside.is_some() {
            return None;
        }
        let stop = Arc::new(tokio::sync::Notify::new());
        self.session.aside = Some(stop.clone());
        Some(stop)
    }
    pub(crate) fn end_aside(&mut self) {
        self.session.aside = None;
    }
    pub(crate) fn take_images(&mut self) -> Vec<AgentImage> {
        std::mem::take(&mut self.session.images)
    }
    fn set_agent_session(&mut self, id: String) {
        if self.session.agent_session.as_ref() != Some(&id) {
            self.session.agent_session = Some(id);
            self.save();
        }
    }
    /// Records how the current process runs; true if that changed.
    fn set_sandbox(&mut self, report: Option<SandboxReport>) -> bool {
        self.session.sandboxed_once |= report.is_some();
        let info = &mut self.session.info;
        if info.sandbox_reported && info.sandbox == report {
            return false;
        }
        info.sandbox = report;
        info.sandbox_reported = true;
        self.save();
        true
    }
    /// Sets the session's model, effort and context and who set them; the
    /// event that tells clients, if that changed anything.
    pub(crate) fn set_level(
        &mut self,
        level: Level,
        pick: Option<LevelPick>,
    ) -> Option<AgentsEvent> {
        let info = &mut self.session.info;
        if level_of(info) == level && info.pick.as_deref() == pick.as_ref() {
            return None;
        }
        info.model = level.model;
        info.effort = level.effort;
        info.context_size = level.context;
        info.pick = pick.clone().map(Box::new);
        let session = info.id.clone();
        self.save();
        Some(AgentsEvent::Level {
            session,
            level,
            pick,
        })
    }
    /// Sets the task's access level; the level before (`None`: the
    /// project's) if that changed it.
    pub(crate) fn set_access(&mut self, level: AccessLevel) -> Option<Option<AccessLevel>> {
        let before = self.session.info.access.replace(level);
        if before == Some(level) {
            return None;
        }
        self.save();
        Some(before)
    }
    /// Sets the task's grants (`agents.grant`); true if they changed.
    pub(crate) fn set_grants(&mut self, grants: &[crate::protocol::agents::BoundaryGrant]) -> bool {
        if self.session.info.grants == grants {
            return false;
        }
        self.session.info.grants = grants.to_vec();
        self.save();
        true
    }
    /// Sets what the task's agreement lets run (`agents.agree`); true if
    /// that changed.
    pub(crate) fn set_agreed(&mut self, agreed: &[crate::protocol::agents::Agreed]) -> bool {
        if self.session.info.agreed == agreed {
            return false;
        }
        self.session.info.agreed = agreed.to_vec();
        self.save();
        true
    }
    /// Records who pays; true if that changed.
    fn set_billing(&mut self, billing: Billing) -> bool {
        if self.session.info.billing.as_ref() == Some(&billing) {
            return false;
        }
        self.session.info.billing = Some(billing);
        self.save();
        true
    }
    pub(crate) fn run(&self) -> u64 {
        self.session.run
    }
    /// The person's name for it.
    fn set_title(&mut self, title: String) {
        self.session.info.title = title;
        self.session.info.named = true;
        self.save();
    }
    /// What its Coordinator says it is for (`NewSession::about`).
    fn set_about(&mut self, about: String) {
        self.session.about = Some(about);
    }
    /// The person's kind for it (`agents.set_kind`).
    fn set_kind(&mut self, kind: String) {
        self.session.info.kind = Some(kind);
        self.session.info.kind_chosen = true;
        self.save();
    }
    /// Whether Ovra should ask the agent to name it now: once, as its
    /// first turn starts, unless it has a name and a kind or runs in a
    /// terminal. Returns what to ask with: the run's spec, the first message
    /// and what its Coordinator says it is for.
    fn wants_name(&mut self) -> Option<(AgentSpec, String, Option<String>)> {
        let info = &self.session.info;
        let has_kind = info.kind.is_some() || info.kind_chosen;
        if (info.named && has_kind) || info.terminal || self.session.asked_name {
            return None;
        }
        let ask = self.first_message(|m| match m {
            AgentMessage::UserText { text, .. } => Some(text.trim().to_owned()),
            _ => None,
        })?;
        let session = &mut *self.session;
        let spec = session.spec.clone()?;
        session.asked_name = true;
        (!ask.is_empty()).then(|| (spec, ask, session.about.clone()))
    }
    /// The agent's name and kind for it, each unless the person chose it
    /// meanwhile (or it had a name from the start). Returns which changed.
    fn suggested(&mut self, title: String, kind: String) -> (bool, bool) {
        let info = &mut self.session.info;
        let named = !info.named && !title.is_empty();
        if named {
            info.title = title;
            info.named = true;
        }
        let kinded = !info.kind_chosen && info.kind.as_deref() != Some(&kind);
        if kinded {
            info.kind = Some(kind);
        }
        if named || kinded {
            self.save();
        }
        (named, kinded)
    }
    /// Enters or leaves plan first (`docs/specs/plan-first.md`).
    fn set_planning(&mut self, planning: bool) {
        self.session.info.planning = planning;
        self.save();
    }
    /// The next message to the agent is in the transcript: answers the
    /// number of its turn. A go-back can no longer be undone.
    fn turn_started(&mut self) -> u32 {
        if std::mem::take(&mut self.session.info.can_undo_go_back) {
            self.save();
        }
        if !self.session.transcript.turns_known() {
            // Restored from its end: once, the turns before it are counted.
            let all = self.whole_transcript();
            self.session.transcript.count_turns(&all);
        }
        self.session.transcript.turns()
    }
    /// The whole transcript from its first message, as turns count it: the
    /// store's, or what memory has when the store lost some.
    fn whole_transcript(&self) -> Vec<AgentMessage> {
        let all = self.store.messages(&self.session.info.id, 0, usize::MAX);
        let all = all.unwrap_or_default();
        if all.len() as u64 >= self.session.transcript.seq() {
            all
        } else {
            self.session.transcript.messages()
        }
    }
    /// Files were set back to before turn `undone_from` (`None`: put back).
    fn went_back(&mut self, undone_from: Option<u32>, can_undo: bool) {
        self.session.info.undone_from = undone_from;
        self.session.info.can_undo_go_back = can_undo;
        self.save();
    }
    /// Starts an ended session over for `agents.resume`.
    pub(crate) fn restart(&mut self) {
        self.session.run += 1;
        self.session.info.status = AgentStatus::Starting;
        self.session.info.active_ms = Some(now_ms());
        self.session.info.status_since_ms = self.session.info.active_ms;
        self.session.info.interrupted = false;
        self.session.info.idle_at_quit = false;
        self.session.watch.status(&AgentStatus::Starting);
        self.session.doing.status(&AgentStatus::Starting);
        self.session.stopping = false;
        self.session.stopped_by_lead = false;
        // A relaunch's new run: what comes now is the run's own.
        self.session.relaunch.started();
        // The new process reports its own sandbox; until it does, none.
        self.session.info.sandbox = None;
        self.session.info.sandbox_reported = false;
        self.save();
    }
    /// Moves to `status` if the state machine allows it; `false` if not.
    fn set_status(&mut self, status: AgentStatus) -> bool {
        let current = &self.session.info.status;
        let held = !status.is_ended()
            && status != AgentStatus::WaitingForApproval
            && self.permissions.has_pending(&self.session.info.id);
        if *current == status || held || !state::allowed(current, &status) {
            return false;
        }
        if status.is_ended() {
            self.session.process = None;
            self.session.pid = None;
            // A person's stop ends that work on purpose.
            let cut = !self.session.stopping;
            self.process_ended(cut);
        }
        if status != AgentStatus::Idle {
            self.session.idle_deferred = false;
        }
        if !status.is_ended() {
            self.session.info.idle_at_quit = false;
        }
        if status.is_ended() || status == AgentStatus::Idle {
            self.session.stopped_note = None;
        }
        self.session.watch.status(&status);
        self.session.doing.status(&status);
        self.session.info.status = status;
        self.session.info.active_ms = Some(now_ms());
        self.session.info.status_since_ms = self.session.info.active_ms;
        self.save();
        true
    }
    /// `agents.status` for this session moving to `status`, with what the
    /// session knows next to it.
    pub(crate) fn told(&self, status: AgentStatus) -> AgentsEvent {
        AgentsEvent::Status {
            session: self.session.info.id.clone(),
            project: self.session.info.project.clone(),
            since_ms: self.session.info.status_since_ms,
            activity: self.session.doing.now(&status),
            access: self.session.info.access,
            status,
        }
    }
    /// What the session is doing, if it changed since clients were last
    /// told (`agents.activity`).
    fn activity_changed(&mut self) -> Option<AgentsEvent> {
        let doing = &mut self.session.doing;
        doing.take_changed().then(|| AgentsEvent::Activity {
            session: self.session.info.id.clone(),
            activity: doing.now(&self.session.info.status),
        })
    }
    /// The stuck hint, if it changed since clients were last told.
    fn stuck_changed(&mut self) -> Option<stuck::Change> {
        self.session.watch.changed()
    }
    /// Its files changed ([`stuck::files_changed`]): the stuck hint, if
    /// that changed it.
    pub(crate) fn files_changed(&mut self) -> Option<stuck::Change> {
        self.session.watch.files_changed();
        self.session.watch.changed()
    }
    /// What a session in a terminal showed, and the last `seq` in it.
    pub(crate) fn screen(&self) -> (String, u64) {
        self.session.screen.tail()
    }
    pub(crate) fn process(&self) -> Option<Arc<dyn RunningAgent>> {
        self.session.process.clone()
    }
    pub(crate) fn set_process(&mut self, process: Arc<dyn RunningAgent>) {
        if !self.session.info.status.is_ended() {
            self.session.process = Some(process);
        }
    }
    pub(crate) fn stopping(&self) -> bool {
        self.session.stopping
    }
    /// Whether its lead stopped it and nobody stopped it since.
    pub(crate) fn stopped_by_lead(&self) -> bool {
        self.session.stopped_by_lead
    }
    /// Stops a finished session only to give its folder to the next task:
    /// its turn had finished, so it reads as finished (`idle_at_quit`), not
    /// as one the person stopped.
    pub(crate) fn give_up_folder(&mut self) -> Vec<PermissionId> {
        self.session.info.idle_at_quit = true;
        self.begin_stop()
    }
    /// Marks the session as stopping and denies what its agent waits for.
    pub(crate) fn begin_stop(&mut self) -> Vec<PermissionId> {
        self.session.stopping = true;
        // A sleeping agent stops as any other.
        self.session.sleep = sleep::Sleep::Awake;
        // A side question ends with its task.
        if let Some(aside) = &self.session.aside {
            aside.notify_one();
        }
        self.permissions.deny_session(
            &self.session.info.id,
            &PermissionAnswer::deny("the session was stopped"),
            &DecidedBy::SessionEnded,
        )
    }
}

/// How a runtime reports one session to the core. Cheap to clone.
#[derive(Debug, Clone)]
pub struct AgentHost {
    session: SessionId,
    project: ProjectId,
    sessions: Arc<Sessions>,
    sink: EventSink,
}

impl AgentHost {
    /// Passes one MCP JSON-RPC message from the session to Ovra's IDE tools
    /// and returns the reply (`None` for a notification). `role` is the
    /// session's [`AgentSpec::tools`](crate::services::AgentSpec::tools).
    pub async fn call_ide(
        &self,
        role: ToolRole,
        message: serde_json::Value,
    ) -> Option<serde_json::Value> {
        let (tools, core) = {
            let ide = lock(&self.sessions.ide);
            let link = ide.as_ref()?;
            (link.tools.clone(), link.core.upgrade()?)
        };
        let caller = ToolCaller {
            session: self.session.clone(),
            project: self.project.clone(),
            role,
        };
        tools.handle(core, caller, message).await
    }

    /// Passes one MCP JSON-RPC message from the session to an extension's
    /// server `server` (`ext_<publisher>_<name>`, ADR 0031) and returns the
    /// reply (`None` for a notification).
    pub async fn call_ext(
        &self,
        server: &str,
        message: serde_json::Value,
    ) -> Option<serde_json::Value> {
        let core = self.sessions.core()?;
        crate::ext::agent_side::answer(&core, &self.session, &self.project, server, message).await
    }

    pub(crate) fn new(
        session: SessionId,
        project: ProjectId,
        sessions: Arc<Sessions>,
        sink: EventSink,
    ) -> Self {
        Self {
            session,
            project,
            sessions,
            sink,
        }
    }

    pub fn session(&self) -> &SessionId {
        &self.session
    }

    /// Records the agent's own id for the conversation, so that the session
    /// can be resumed later, also after a restart.
    pub fn agent_session(&self, id: String) {
        let _ = self
            .sessions
            .find(&self.session, |s| s.set_agent_session(id));
    }

    /// The runtime started the agent's process as `pid` (the sandbox's own
    /// process when it wraps the agent), so that its memory and CPU can be
    /// counted with every command it runs. Reported after every spawn.
    pub fn process(&self, pid: u32) {
        let _ = self.sessions.find(&self.session, |s| {
            if !s.session.info.status.is_ended() {
                s.session.pid = Some(pid);
            }
        });
        if let Some(core) = self.sessions.core() {
            crate::resources::sample_now(&core);
        }
    }

    /// The session listed the tools of the project's own MCP servers
    /// (`mcp__<server>__<tool>`), so the person can turn one off.
    pub fn server_tools(&self, tools: &[String]) {
        if let Some(core) = self.sessions.core() {
            crate::catalog::servers::tools_listed(&core, &self.project, tools);
        }
    }

    /// The agent said who pays for the session's usage.
    pub fn billing(&self, billing: Billing) {
        let changed = self
            .sessions
            .find(&self.session, |s| s.set_billing(billing.clone()));
        if changed == Ok(true) {
            self.sink.emit(AgentsEvent::Billing {
                session: self.session.clone(),
                billing,
            });
        }
    }

    /// Whether a quiet call reaches only the session's folder, followed
    /// through links. Always so in a trusted sandbox, which contains it;
    /// elsewhere checked on disk (`docs/specs/unsandboxed-rules.md`), and
    /// `false` when it cannot be.
    async fn stays_inside(&self, tool: &ToolRequest, folder: Option<PathBuf>) -> bool {
        let Some(core) = self.sessions.core() else {
            return false;
        };
        let Ok((cwd, sandbox)) = self.sessions.find(&self.session, |s| {
            (s.launch().map(|l| l.cwd), s.info().sandbox)
        }) else {
            return false;
        };
        if crate::policy::quiet::trusted(sandbox.as_ref()) {
            return true;
        }
        let Some(cwd) = cwd else {
            return false;
        };
        // A folder rule's paths, from that folder; a quiet call's, from the
        // session's.
        let (root, paths) = match folder {
            Some(folder) => {
                let climbs = tool.call.paths.iter().any(|p| {
                    p.split(['/', '\\']).any(|seg| seg == "..") || p.contains(['*', '?', '['])
                });
                let paths = tool
                    .call
                    .paths
                    .iter()
                    .map(|p| crate::policy::folders::within(&folder, &cwd, p))
                    .collect::<Option<Vec<_>>>();
                match paths {
                    Some(paths) if !climbs => (folder, paths),
                    _ => return false,
                }
            }
            None => match crate::policy::quiet::reached(&cwd, &tool.call) {
                Some(paths) => (cwd, paths),
                None => return false,
            },
        };
        let Ok(paths) = paths
            .iter()
            .map(|p| crate::path::RelPath::parse(p))
            .collect::<Result<Vec<_>, _>>()
        else {
            return false;
        };
        core.fs_service()
            .stay_inside(root, paths)
            .await
            .unwrap_or(false)
    }

    /// What the project's policy says about a call of this session, in its
    /// folder and sandbox as the runtime reported them, quiet mode included,
    /// with why full access still asks when the task has
    /// it and nothing else decided: the person reads Ovra's reason, not the
    /// agent's (`policy::full::Asks`). Only the hook (`in_hook`) may decide a
    /// command by the sandbox: only its answer puts the command in it.
    fn policy_and_why(
        &self,
        tool: &ToolRequest,
        in_hook: bool,
    ) -> Result<(Decided, Option<crate::policy::full::Asks>), ()> {
        self.policy_and_why_seen(tool, in_hook, true)
    }

    /// [`Self::policy_and_why`]; `seen`: Claude's classifier judged this
    /// call, its own or the Ovra tool call that carries a command Ovra runs
    /// for it (`run_long`, `term_open`), so at Auto it decides it. A
    /// command no classifier judged is decided as at Full access, the
    /// "Always asks" list included.
    fn policy_and_why_seen(
        &self,
        tool: &ToolRequest,
        in_hook: bool,
        seen: bool,
    ) -> Result<(Decided, Option<crate::policy::full::Asks>), ()> {
        let core = self.sessions.core().ok_or(())?;
        let (cwd, sandbox, mode, access, auto_mode, lead) = self
            .sessions
            .find(&self.session, |s| {
                let info = s.info();
                let launch = s.launch();
                (
                    launch.as_ref().map(|l| l.cwd.clone()),
                    info.sandbox,
                    info.mode,
                    info.access,
                    s.auto_mode(),
                    launch.and_then(|l| l.tools) == Some(ToolRole::Coordinator),
                )
            })
            .map_err(|_| ())?;
        let policy = core.project_store().policy(&self.project).map_err(|_| ())?;
        // Edit files, Work alone and Full access decide as Auto in Claude's
        // auto mode (ADR 0032): the classifier, not command text.
        let access = decided_level(access, auto_mode, requests::no_working_sandbox(&core));
        // The task's level, not the project's, says what runs unasked.
        let policy = crate::policy::access::for_task(policy, access);
        // Projects the person set to read only: no agent writes there.
        let read_only = core.read_only_roots();
        // Folders the person's own Claude settings add: as in Claude Code,
        // worked in as the project is. Read-only projects still win.
        let (walled, claude_dirs) = self.walled_and_dirs(&core);
        let policy = claude_dirs::with_dirs(policy, &claude_dirs);
        let policy = crate::policy::folders::with_read_only(policy, &read_only);
        let cwd = cwd.ok_or(())?;
        // Its own task copy: where it may change its extension drafts.
        let drafts = core
            .root(&self.project)
            .is_ok_and(|root| requests::writes_drafts(mode, &cwd, &root));
        // A worker across repositories: each linked copy's own rules too.
        let linked = crate::orchestration::linked_projects(&core, &self.session);
        let across = !linked.is_empty();
        // A session whose browser read a page from outside this computer
        // read text anyone may write: at Bypass it is decided as at Full
        // access from then on, which asks about keys, settings, pushes and
        // leaving its folder (owner 2026-12-10).
        let read_web = access == Some(AccessLevel::Bypass)
            && crate::browser::navigation::has_read_the_web(&core, &self.session);
        let full_like = access == Some(AccessLevel::Auto) || read_web;
        let decided = if linked.is_empty() {
            crate::policy::decide(&policy, &tool.name, &tool.call, &cwd, sandbox.as_ref())
        } else {
            let mut policies = Vec::new();
            for (project, dir) in linked {
                let linked = core.project_store().policy(&project).map_err(|_| ())?;
                let linked = crate::policy::folders::with_read_only(linked, &read_only);
                policies.push((linked, dir));
            }
            crate::policy::decide_across(
                (&policy, &cwd),
                &policies,
                &tool.name,
                &tool.call,
                sandbox.as_ref(),
            )
        };
        // A change in another group's project asks the person, at every
        // level, unless their own rule refuses it or lets agents change
        // that project (ADR 0038, amendment 2026-12-11).
        let walled: Vec<String> = walled
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let counts = crate::policy::counts_auto(&policy, sandbox.as_ref());
        if let Some(root) = walls::changed(&walled, &cwd, tool)
            .into_iter()
            .find(|root| !walls::allowed(&policy, root, counts))
            && !matches!(decided, Some((PolicyAction::Deny, _)))
        {
            return Ok((
                None,
                Some(crate::policy::full::Asks::Wall {
                    folder: root.to_owned(),
                }),
            ));
        }
        // The files the person pasted or dropped for the project's tasks,
        // in Ovra's data folder: read unasked at every level, unless the
        // person's own rule refuses or asks (`docs/specs/attachments.md`).
        if matches!(decided, None | Some((PolicyAction::Auto, _)))
            && crate::context::attachments::only_reads(&core, &self.project, &tool.call)
        {
            return Ok((
                Some((
                    PolicyAction::Auto,
                    crate::context::attachments::READS_RULE.to_owned(),
                )),
                None,
            ));
        }
        // Bypass (ADR 0024): everything runs unasked but what the person's
        // own rules refuse, across repositories too; on a remote machine
        // only with its Bypass switch.
        if access == Some(AccessLevel::Bypass)
            && core.allows_level(AccessLevel::Bypass)
            && !read_web
        {
            if let Some((PolicyAction::Deny, _)) = decided {
                return Ok((decided, None));
            }
            return Ok((
                Some((
                    PolicyAction::Auto,
                    crate::policy::access::BYPASS_RULE.to_owned(),
                )),
                None,
            ));
        }
        // An extension's reading tool runs unasked at every level: the
        // person allowed its exact line with the extension (ADR 0031,
        // amendment 2026-12-06). Its input still asks about keys, Ovra's
        // data and agents' settings, as another MCP tool's does.
        if decided.is_none()
            && crate::ext::agent_side::reads(&core, &self.session, &self.project, &tool.name)
        {
            let copies = crate::orchestration::led_copies(&core, &self.session);
            let project_copies = core
                .root(&self.project)
                .ok()
                .map(|root| root.join(crate::protected::COPIES_DIR));
            let guard = crate::policy::full::Guard {
                policy: &policy,
                data_dir: core.data_dir(),
                project_copies: project_copies.as_deref(),
                copies: &copies,
                drafts,
            };
            if let Some(why) = crate::policy::full::mcp_input_asks(&guard, &tool.input, &cwd) {
                return Ok((None, Some(why)));
            }
            return Ok((
                Some((
                    PolicyAction::Auto,
                    crate::ext::agent_side::READS_RULE.to_owned(),
                )),
                None,
            ));
        }
        // A saved rule for another MCP server's tool, at any level: the
        // server runs outside any sandbox, so its input still asks about
        // keys, Ovra's data and agents' settings every time, with no offer.
        if matches!(decided, Some((PolicyAction::Auto, _)))
            && crate::policy::mcp_server(&tool.name).is_some()
        {
            let copies = crate::orchestration::led_copies(&core, &self.session);
            let project_copies = core
                .root(&self.project)
                .ok()
                .map(|root| root.join(crate::protected::COPIES_DIR));
            let guard = crate::policy::full::Guard {
                policy: &policy,
                data_dir: core.data_dir(),
                project_copies: project_copies.as_deref(),
                copies: &copies,
                drafts,
            };
            if let Some(why) = crate::policy::full::mcp_input_asks(&guard, &tool.input, &cwd) {
                return Ok((None, Some(why)));
            }
        }
        // Full access where each command runs inside the sandbox: a
        // command no deny or ask rule names needs no reading, the sandbox
        // holds the boundary (`docs/specs/task-boundary.md`). Only in the
        // hook, whose answer wraps it; not across repositories, whose
        // copies not every sandbox protects; and only while the sandbox
        // still works, else full access's own checks ask.
        // Auto (ADR 0032): Claude's classifier decides what no rule of the
        // person does, once the runtime said it runs in auto mode; until
        // then, and for agents without it, Auto decides as Full access.
        let classifier = seen && access == Some(AccessLevel::Auto) && auto_mode;
        let contained = in_hook
            && full_like
            && tool.call.kind == ToolKind::Execute
            && !across
            && core.sandbox_contains_commands()
            && !matches!(decided, Some((PolicyAction::Deny | PolicyAction::Ask, _)))
            && access.is_some_and(|l| core.allows_level(l))
            && self
                .sessions
                .find(&self.session, |s| {
                    s.spec().is_some_and(|spec| spec.contain_commands)
                })
                .unwrap_or(false);
        if contained {
            return Ok((
                Some((
                    PolicyAction::Auto,
                    crate::policy::full::CONTAINED_RULE.to_owned(),
                )),
                None,
            ));
        }
        // In Claude's auto mode its classifier decides the commands and
        // other tools no rule of the person's decides, before quiet mode
        // or full access's checks would; file tools keep the exact path
        // checks (keys, Ovra's data, agents' settings). Commands across
        // repositories too: the linked projects' own rules decided above,
        // and full access's text rules are no boundary a command cannot
        // pass (ADR 0032, amendment 2026-12-10).
        if classifier
            && decided.is_none()
            && (tool.call.kind == ToolKind::Execute
                || (!across && tool.call.kind == ToolKind::Other))
        {
            return Ok((
                Some((
                    PolicyAction::Auto,
                    crate::policy::access::CLASSIFIER_RULE.to_owned(),
                )),
                None,
            ));
        }
        // A task's lead learns the project's state with commands that only
        // read (`git status`, `git log`, `rg`), at every level, as it reads
        // files: a part started only for that is the dearest way to know.
        // The person's file rules and key files hold as for a `Read`.
        let lead_reads = lead
            && decided.is_none()
            && !across
            && tool.call.kind == ToolKind::Execute
            && tool.call.command.as_deref().is_some_and(|c| {
                crate::policy::reads::reads_named(&cwd, c)
                    && crate::policy::quiet::reads_open(&policy, &cwd, c)
            });
        if lead_reads {
            return Ok((Some((PolicyAction::Auto, LEAD_READS_RULE.to_owned())), None));
        }
        // Quiet mode decides only what no rule does, as an auto rule would
        // (ADR 0015). Not across repositories: its checks know only the
        // main copy, and a command could reach a linked one past that
        // project's file rules (`docs/specs/multi-repo.md`).
        let quiet = decided.is_none()
            && !across
            && crate::policy::quiet::allows(
                &policy,
                &tool.name,
                &tool.call,
                &cwd,
                sandbox.as_ref(),
                mode,
            );
        if quiet {
            return Ok((
                Some((
                    PolicyAction::Auto,
                    crate::policy::quiet::QUIET_RULE.to_owned(),
                )),
                None,
            ));
        }
        // Full access runs what no rule decided, but the "Always asks" list
        // (ADR 0019, AC5); never across repositories, as quiet mode.
        let full = decided.is_none()
            && !across
            && full_like
            && access.is_some_and(|l| core.allows_level(l));
        if full {
            let copies = crate::orchestration::led_copies(&core, &self.session);
            let project_copies = core
                .root(&self.project)
                .ok()
                .map(|root| root.join(crate::protected::COPIES_DIR));
            let guard = crate::policy::full::Guard {
                policy: &policy,
                data_dir: core.data_dir(),
                project_copies: project_copies.as_deref(),
                copies: &copies,
                drafts,
            };
            let why = match crate::policy::full::asks(&guard, &tool.name, &tool.call, &cwd) {
                // Another MCP server's tool: its input asks as the "Always
                // asks" list says (keys every time, saved rule or not); one
                // that only reads, by its name, runs as in Claude's auto
                // mode.
                Some(why) if unknown_tool(&why, tool) => {
                    match crate::policy::full::mcp_input_asks(&guard, &tool.input, &cwd) {
                        Some(input) => Some(input),
                        None if crate::policy::full::mcp_name_reads(&tool.name) => None,
                        None => Some(why),
                    }
                }
                why => why,
            };
            // An MCP tool full access does not know, and only that: the
            // person's saved rules ("Always allow" of the tool or its
            // server) count without saved answers, as the task already runs
            // outside any sandbox. Never before the "Always asks" list.
            let saved = why
                .as_ref()
                .filter(|why| unknown_tool(why, tool))
                .and_then(|_| {
                    let mut policy = policy.clone();
                    policy.saved_answers = Some(true);
                    crate::policy::decide(&policy, &tool.name, &tool.call, &cwd, sandbox.as_ref())
                })
                .filter(|(action, _)| *action == PolicyAction::Auto);
            if saved.is_some() {
                return Ok((saved, None));
            }
            // In Claude's auto mode a file tool's call that names a key
            // file, the agent's own settings or instructions, git's folder
            // or a shell's startup file is Claude's to decide, as in Claude
            // Code alone (ADR 0032, amendment 2026-12-08); Ovra's own data
            // and the person's folder rules still ask.
            let claudes = classifier
                && why.as_ref().is_some_and(|why| {
                    !crate::policy::full::ovras_to_ask(&guard, &tool.call, &cwd, why)
                });
            if claudes {
                return Ok((
                    Some((
                        PolicyAction::Auto,
                        crate::policy::access::CLASSIFIER_RULE.to_owned(),
                    )),
                    None,
                ));
            }
            return Ok(match why {
                None => (
                    Some((
                        PolicyAction::Auto,
                        crate::policy::full::FULL_ACCESS_RULE.to_owned(),
                    )),
                    None,
                ),
                Some(why) => (None, Some(why)),
            });
        }
        Ok((decided, None))
    }

    /// The runtime started the agent in Claude's auto mode (`on`) or in
    /// another permission mode, as the agent's first line says. Only then
    /// does Auto leave a call to Claude's classifier (ADR 0032).
    pub fn auto_mode(&self, on: bool) {
        let _ = self.sessions.find(&self.session, |s| s.set_auto_mode(on));
    }

    /// The runtime ran the session as `report` says (`None`: without a
    /// sandbox). Runtimes report after every spawn; one that never does
    /// counts as unsandboxed.
    ///
    /// Each report is one run of the agent, so it is what the audit log
    /// records as the session's start.
    pub fn sandboxed(&self, report: Option<SandboxReport>) {
        let started = self.sessions.find(&self.session, |s| {
            let changed = s.set_sandbox(report.clone());
            let event = AuditEvent::SessionStarted {
                mode: s.session.info.mode,
                trusted: s.session.trusted,
                sandbox: report.clone(),
            };
            (changed, event)
        });
        if let Ok((changed, event)) = started {
            if changed {
                self.sink.emit(AgentsEvent::Sandbox {
                    session: self.session.clone(),
                    sandbox: report,
                });
            }
            self.audit(event);
        }
    }

    fn audit(&self, event: AuditEvent) {
        if let Some(core) = self.sessions.core() {
            crate::audit::record(&core, &self.project, Some(&self.session), event);
        }
    }

    /// Records who decided a tool call. The entry is queued before this
    /// returns, so it is kept even if the caller stops waiting for it; the
    /// returned future waits until it is written.
    fn audit_tool(
        &self,
        tool: &ToolRequest,
        allowed: bool,
        by: DecidedBy,
    ) -> impl Future<Output = ()> + use<> {
        self.audit_tool_noted(tool, allowed, by, None)
    }

    /// [`Self::audit_tool`] with the person's words with a denial; both
    /// keep the task's access level at the decision.
    fn audit_tool_noted(
        &self,
        tool: &ToolRequest,
        allowed: bool,
        by: DecidedBy,
        note: Option<String>,
    ) -> impl Future<Output = ()> + use<> {
        let recorded = self.sessions.core().map(|core| {
            let detail = crate::audit::Detail {
                level: self.task_level(&core),
                note,
            };
            crate::audit::tool_decided(
                &core,
                &self.project,
                Some(&self.session),
                tool,
                allowed,
                by,
                detail,
            )
        });
        async move {
            if let Some(recorded) = recorded {
                let _ = recorded.await;
            }
        }
    }

    /// The access level the session's calls are decided at now, as
    /// [`Self::policy_and_why`] decides them: its task's, or the project's
    /// without one; Ask first where levels do not count (no trusted sandbox
    /// and no yes to levels without one); full access only for a task that
    /// has it. `None` when the session or the policy cannot be read.
    pub(crate) fn task_level(&self, core: &Core) -> Option<AccessLevel> {
        let (access, sandbox) = self
            .sessions
            .find(&self.session, |s| (s.info().access, s.info().sandbox))
            .ok()?;
        if let Some(level) = access.filter(|l| l.outside_sandbox() && core.allows_level(*l)) {
            return Some(level);
        }
        let policy = core.project_store().policy(&self.project).ok()?;
        let counts = crate::policy::quiet::trusted(sandbox.as_ref()) || policy.unsandboxed;
        let mut policy = crate::policy::access::for_task(policy, access);
        policy.full_access = false;
        policy.bypass = false;
        Some(match crate::policy::access::level(&policy) {
            _ if !counts => AccessLevel::AskFirst,
            level => level,
        })
    }

    /// Records who decided a tool call and passes the answer on.
    async fn decided(
        &self,
        tool: &ToolRequest,
        answer: PermissionAnswer,
        by: DecidedBy,
    ) -> PermissionAnswer {
        let allowed = answer.decision == Decision::Allow;
        self.audit_tool(tool, allowed, by).await;
        answer
    }

    /// The agent is about to run `tool`; `id` is the agent's id for the
    /// call (Claude: from its `PreToolUse` hook), if it gave one. The
    /// runtime awaits this before the tool runs, so a direct session can
    /// snapshot the tree first (ADR 0005).
    ///
    /// Returns what the project's policy says about the call: the hook also
    /// sees calls the user's own settings allow without asking, which never
    /// reach [`Self::ask`] unless the hook tells the CLI to ask.
    /// Why the hook asks in auto mode about a call Ovra decides itself.
    const OVRA_DECIDES: &'static str = "Ovra decides this call (ADR 0032).";

    pub async fn before_tool(&self, id: Option<&str>, tool: &ToolRequest) -> BeforeTool {
        self.before_tool_as(id, tool, false).await
    }

    /// [`Self::before_tool`]; `typed`: Ovra runs the command in a terminal
    /// the agent types into (`term_open`), meant to wait for keys.
    pub(crate) async fn before_tool_as(
        &self,
        id: Option<&str>,
        tool: &ToolRequest,
        typed: bool,
    ) -> BeforeTool {
        let name = tool.name.as_str();
        if let Some(why) = self
            .outside_research(tool)
            .or_else(|| self.outside_coordinator(tool))
            .or_else(|| self.claimed_by_other(tool))
            .or_else(|| (!typed).then(|| prompts::waits_for_input(&tool.call))?)
            .or_else(|| {
                self.with_ovra_tools()
                    .then(|| opens_page::opens_page(&tool.call))?
            })
        {
            self.audit_tool(tool, false, DecidedBy::Role).await;
            return BeforeTool::Deny(why);
        }
        let hold = self.plan_hold(tool);
        if hold == plan::Hold::Refuse {
            self.audit_tool(tool, false, DecidedBy::Role).await;
            return BeforeTool::Deny(Self::plan_refusal());
        }
        // Ovra's own tools follow their role rules (`Self::ask`). A reading
        // lead's command is always put to `Self::ask`, whose key-file, rule
        // and link checks the CLI would skip where the person's own
        // settings allow it.
        let mut verdict = if hold == plan::Hold::Ask {
            BeforeTool::Ask(plan::ASKS.to_owned())
        } else if tool.call.kind == ToolKind::Execute && self.reading_lead() {
            BeforeTool::Ask(Self::OVRA_DECIDES.to_owned())
        } else {
            BeforeTool::Proceed
        };
        let mut contained = None;
        if !name.starts_with(crate::orchestration::IDE_TOOL_PREFIX) {
            // Launched in auto mode, whether or not its first line said so:
            // the classifier would decide what the hook lets through.
            let auto_mode = self
                .sessions
                .find(&self.session, |s| {
                    s.auto_mode() || s.spec().is_some_and(|spec| spec.auto_mode)
                })
                .unwrap_or(false);
            let (decided, wall) = match self.policy_and_why(tool, true) {
                Ok((decided, Some(why @ crate::policy::full::Asks::Wall { .. }))) => {
                    (Ok(decided), Some(why.reason()))
                }
                Ok((decided, _)) => (Ok(decided), None),
                Err(()) => (Err(()), None),
            };
            // In Claude's auto mode a call the hook lets through is decided
            // by the classifier alone, never by `Self::ask`: only what the
            // classifier should decide goes on. Everything else is asked,
            // so `Self::ask` decides it as without auto mode (its path
            // checks, a lowered level, quiet mode's link check).
            if auto_mode && matches!(verdict, BeforeTool::Proceed) {
                match &decided {
                    Ok(Some((PolicyAction::Auto, rule)))
                        if rule == crate::policy::access::CLASSIFIER_RULE =>
                    {
                        if let Some(id) = id {
                            self.classified(id, tool);
                        }
                    }
                    Ok(Some((PolicyAction::Auto, rule)))
                        if rule == crate::policy::full::CONTAINED_RULE => {}
                    Ok(Some((PolicyAction::Deny, _))) | Err(()) => {}
                    _ => verdict = BeforeTool::Ask(Self::OVRA_DECIDES.to_owned()),
                }
            }
            let refused = match decided {
                Ok(Some((PolicyAction::Deny, rule))) => Some((
                    format!(
                        "The project's policy refuses this ({rule}). Ask the person if it is needed."
                    ),
                    rule,
                )),
                Err(()) => Some((
                    "Ovra could not read the project's policy, so it refuses tool calls."
                        .to_owned(),
                    UNREADABLE_POLICY.to_owned(),
                )),
                // The CLI asks through `can_use_tool`, and `Self::ask`
                // asks the person, whatever the user's settings allow.
                Ok(Some((PolicyAction::Ask, rule))) => {
                    verdict = BeforeTool::Ask(format!(
                        "The project's policy asks the person first ({rule})."
                    ));
                    None
                }
                // A command decided by the sandbox runs in it, whatever
                // the user's settings say.
                Ok(Some((PolicyAction::Auto, rule)))
                    if rule == crate::policy::full::CONTAINED_RULE
                        && matches!(verdict, BeforeTool::Proceed) =>
                {
                    contained = Some(rule);
                    None
                }
                // Auto never skips more than the user's settings: the CLI
                // decides as usual, and `Self::ask` applies the rule.
                Ok(Some((PolicyAction::Auto, _)) | None) => None,
            };
            if let Some((why, rule)) = refused {
                let by = DecidedBy::Policy { rule };
                self.audit_tool(tool, false, by).await;
                return BeforeTool::Deny(why);
            }
            // The CLI asks whatever the person's own settings or mode
            // allow, and `Self::ask` puts it to the person.
            if let Some(why) = wall {
                verdict = BeforeTool::Ask(why);
            }
        } else if matches!(verdict, BeforeTool::Proceed)
            && let Some(refused) = self.own_tool(id, tool).await
        {
            return refused;
        }
        if let Some(rule) = contained {
            self.audit_tool(tool, true, DecidedBy::Policy { rule })
                .await;
            let grants = self
                .sessions
                .find(&self.session, |s| s.info().grants)
                .unwrap_or_default();
            verdict = BeforeTool::Contain(grants);
        }
        if let Some(why) = self.take_places(id, tool, &verdict).await {
            self.audit_tool(tool, false, DecidedBy::Role).await;
            return BeforeTool::Deny(why);
        }
        if let Some(id) = id {
            self.sessions
                .direct
                .tool_started(&self.session, id, tool)
                .await;
        }
        verdict
    }

    /// The hook's part for a call of one of Ovra's own tools (ADR 0032,
    /// amendment 2026-12-11), `Some` when it refuses it. One the session's
    /// settings let past Claude's check (`AgentSpec::allowed_tools`) is
    /// decided here by role and limits, and recorded, as Claude asks Ovra
    /// about it no more. One the person ran once must carry the words
    /// they saw. Any other is judged by Claude's classifier in auto mode,
    /// and a block of it is put to the person (`Self::blocked`).
    async fn own_tool(&self, id: Option<&str>, tool: &ToolRequest) -> Option<BeforeTool> {
        let (auto_mode, allowed) = self
            .sessions
            .find(&self.session, |s| {
                let spec = s.spec();
                (
                    s.auto_mode() || spec.as_ref().is_some_and(|spec| spec.auto_mode),
                    spec.is_some_and(|spec| spec.allowed_tools.contains(&tool.name)),
                )
            })
            .unwrap_or((false, false));
        if allowed {
            let name = tool
                .name
                .strip_prefix(crate::orchestration::IDE_TOOL_PREFIX)
                .unwrap_or(&tool.name);
            let core = self.sessions.core()?;
            let answer = crate::orchestration::decide(&core, &self.session, name, &tool.input);
            let allows = answer.decision == crate::protocol::permissions::Decision::Allow;
            // The person's own rule, when theirs let it past.
            let by = if crate::orchestration::always_allowable(&tool.name) {
                DecidedBy::Policy {
                    rule: format!("{} auto", tool.name),
                }
            } else {
                DecidedBy::Role
            };
            self.audit_tool(tool, allows, by).await;
            return (!allows).then(|| {
                BeforeTool::Deny(answer.message.unwrap_or_else(|| "Ovra refused this".into()))
            });
        }
        if let Some(why) = self.not_as_approved(tool) {
            self.audit_tool(tool, false, DecidedBy::Role).await;
            return Some(BeforeTool::Deny(why));
        }
        if auto_mode && let Some(id) = id {
            self.classified(id, tool);
        }
        None
    }

    /// A build or a simulator boot takes a place on this computer
    /// (`docs/specs/computer-limits.md`); the words that turn the call
    /// back while it waits.
    async fn take_places(
        &self,
        id: Option<&str>,
        tool: &ToolRequest,
        verdict: &BeforeTool,
    ) -> Option<String> {
        // A long run (no call id) takes its place in `long_runs.rs`, held
        // until the run ends.
        let id = id?;
        let command = tool.call.command.as_deref()?;
        if matches!(verdict, BeforeTool::Deny(_)) {
            return None;
        }
        let core = self.sessions.core()?;
        let project = self
            .sessions
            .find(&self.session, |s| s.info().project)
            .ok()?;
        crate::places::take(&core, &self.session, &project, Some(id), command)
            .await
            .err()
    }

    /// Ovra stopped a program while a tool call ran: the words for the
    /// agent, given once, when the call ends (Claude: a `PostToolUse`
    /// hook's added context).
    pub fn after_tool(&self) -> Option<String> {
        self.sessions
            .find(&self.session, |s| s.session.stopped_note.take())
            .ok()
            .flatten()
    }

    /// Keeps `note` for [`Self::after_tool`].
    pub(crate) fn stopped(&self, note: String) {
        let _ = self
            .sessions
            .find(&self.session, |s| s.session.stopped_note = Some(note));
    }

    /// Finishes the bookkeeping for tool results reported with
    /// [`Self::message`]. Runtimes await it after passing on a result, so a
    /// direct session snapshots the tree right when the tool is done.
    pub async fn tools_settled(&self) {
        self.sessions.direct.catch_up(&self.session).await;
    }

    /// Adds a message to the transcript and shows it.
    pub fn message(&self, message: AgentMessage) {
        self.message_written(message, None);
    }

    /// [`Self::message`]; the person's words in it were `written` then and
    /// there (now, on the computer, when `None`), as a task's lead settling
    /// reviews on them needs to know (ADR 0030).
    pub(super) fn message_written(&self, message: AgentMessage, written: Option<Written>) {
        let message = pictures::keep(self.sessions.core().as_ref(), &self.session, message);
        let limit = match &message {
            AgentMessage::PlanLimit { resets_at_ms, .. } => Some(*resets_at_ms),
            _ => None,
        };
        let passing = matches!(&message, AgentMessage::Error { message }
            if plan_wait::passing_failure(message.lines().next().unwrap_or("")));
        let no_fable =
            matches!(&message, AgentMessage::Error { message } if no_fable::refused(message));
        self.turn_error(&message);
        if let AgentMessage::Started { passport } = &message
            && passport
                .model
                .as_deref()
                .is_some_and(|m| m.to_ascii_lowercase().contains("haiku"))
        {
            self.lead_on_sonnet();
        }
        if let AgentMessage::ToolResult { tool_use_id, .. } = &message {
            self.sessions.direct.tool_ended(&self.session, tool_use_id);
            if let Some(core) = self.sessions.core() {
                crate::places::call_ended(&core, &self.session, Some(tool_use_id));
            }
        }
        if message == AgentMessage::Interrupted {
            // What the agent was writing when the person stopped it stays in view.
            let partial = self
                .sessions
                .find(&self.session, |s| std::mem::take(&mut s.session.partial));
            if let Ok(text) = partial.map(|t| t.trim_end().to_owned())
                && !text.is_empty()
            {
                self.message(AgentMessage::AssistantText {
                    at_ms: None,
                    text,
                    parent: None,
                });
            }
        }
        if let Ok(((message, seq), stuck, activity)) = self.sessions.find(&self.session, |s| {
            (s.push(message), s.stuck_changed(), s.activity_changed())
        }) {
            if let (
                AgentMessage::UserText {
                    text,
                    from: MessageFrom::Person,
                    ..
                },
                Some(core),
            ) = (&message, self.sessions.core())
            {
                let written = written.unwrap_or_else(|| Written::now(false));
                crate::orchestration::person_wrote(&core, &self.session, text, written);
            }
            self.sink.emit(AgentsEvent::Message {
                session: self.session.clone(),
                message,
                seq,
            });
            if let Some(activity) = activity {
                self.sink.emit(activity);
            }
            if let Some(stuck) = stuck {
                self.stuck(stuck);
            }
        }
        if let Some(resets_at_ms) = limit {
            self.plan_limit(resets_at_ms);
        }
        if passing {
            self.retry_later();
        }
        if no_fable {
            self.off_fable();
        }
    }

    /// A task's lead that the account's default started on Haiku goes on
    /// on Sonnet: Haiku leads skip the role's rules (owner, 2026-12-05).
    /// A model the person, Settings or its ceiling chose stays.
    fn lead_on_sonnet(&self) {
        let Some(core) = self.sessions.core() else {
            return;
        };
        if !crate::orchestration::leads_a_task(&core, &self.session) {
            return;
        }
        let set = self.sessions.find(&self.session, |s| {
            let info = s.info();
            if info.agent != AgentKind::Claude || info.model.is_some() {
                return None;
            }
            let level = Level {
                model: Some(AgentModel::Sonnet),
                ..level_of(&info)
            };
            let pick = LevelPick {
                by: LevelBy::Coordinator,
                why: Some("A task's lead runs on Sonnet at least.".to_owned()),
            };
            s.set_level(level, Some(pick))
                .map(|told| (told, level, s.process()))
        });
        if let Ok(Some((told, level, process))) = set {
            self.sink.emit(told);
            if let Some(process) = process {
                let _ = process.set_level(level);
            }
        }
    }

    /// Shows what a session in a terminal drew next
    /// (`docs/specs/claude-terminal-fallback.md`): raw terminal output.
    pub fn screen(&self, data: &str) {
        if data.is_empty() {
            return;
        }
        let sink = &self.sink;
        let _ = self.sessions.find(&self.session, |s| {
            s.session.watch.active();
            let seq = s.session.screen.push(data);
            // Under the sessions' lock: see [`screen::Screen::push`].
            sink.emit(AgentsEvent::Screen {
                session: self.session.clone(),
                data: data.to_owned(),
                seq,
            });
        });
    }

    /// Shows the next piece of the assistant text the agent is writing. Not
    /// kept: the complete message comes through [`Self::message`].
    pub fn text_delta(&self, text: String) {
        let Ok((start, seq, stuck)) = self.sessions.find(&self.session, |s| {
            s.session.watch.active();
            let start = s.session.partial.is_empty();
            s.session.partial.push_str(&text);
            s.session.partial_seq += 1;
            (start, s.session.partial_seq, s.stuck_changed())
        }) else {
            return;
        };
        if let Some(stuck) = stuck {
            self.stuck(stuck);
        }
        self.sink.emit(AgentsEvent::TextDelta {
            session: self.session.clone(),
            text,
            seq,
            start,
        });
    }

    /// Records a new state, if the state machine allows it. An ended session
    /// drops its pending permission requests, which the agent sees as denied.
    pub fn status(&self, status: AgentStatus) {
        let ended = status.is_ended();
        // Its process ended to sleep: it is still idle to everyone.
        if ended && sleep::ended(self) {
            return;
        }
        if ended {
            self.sessions.direct.session_ended(&self.session);
            self.sessions.record_turns(&self.session);
        }
        let idle = status == AgentStatus::Idle;
        let working = status == AgentStatus::Working;
        let changed = self.set_status(status);
        if changed && ended {
            let dropped = self.sessions.permissions.drop_session(&self.session);
            self.resolved(dropped, Decision::Deny);
        }
        if changed
            && (ended || idle)
            && let Some(core) = self.sessions.core()
        {
            // A turn's calls are over: their build and simulator places
            // free, and an ended session waits for nothing.
            if ended {
                crate::places::session_ended(&core, &self.session);
            } else {
                crate::places::turn_ended(&core, &self.session);
            }
        }
        if changed && idle && self.sessions.direct.turn_ended(&self.session) {
            self.sessions.record_turns(&self.session);
        }
        // Stopped to start again at a new level: it does, in its own
        // conversation, its queued messages kept for the new run.
        if changed && ended && relaunch::on_status(self) {
            return;
        }
        if changed && ended {
            self.drop_queue();
        }
        if changed && idle {
            self.send_queued();
            relaunch::turn_ended(self);
        }
        // Named as its first turn starts, so a long first turn already
        // shows a short name; after a turn too, for a turn never reported
        // as working. Asked once either way.
        if changed
            && (idle || working)
            && let Some(core) = self.sessions.core()
        {
            naming::name_once(&core, &self.session);
        }
    }

    pub(crate) fn set_status(&self, status: AgentStatus) -> bool {
        let changed = self.sessions.find(&self.session, |s| {
            let changed = s.set_status(status.clone());
            // Under the sessions' lock, so a resume cannot start a new
            // proxy in between.
            if changed && status.is_ended() {
                self.sessions.net_stop(&self.session);
            }
            (
                changed.then(|| s.told(status.clone())),
                s.run(),
                s.stuck_changed(),
                changed && s.defer_idle(),
                changed.then(|| s.resume_cut()).flatten(),
                changed && status.is_ended() && s.stopping(),
            )
        });
        // The run that ended: a resume may have started the next one since.
        let (told, run, stuck, deferred, cut, stopped) =
            changed.unwrap_or((None, 0, None, false, None, false));
        let changed = told.is_some();
        if let Some(told) = told {
            self.sink.emit(told);
            // A turn started, or the session ended: nothing waits for the
            // plan's limit any more.
            if status == AgentStatus::Working || status.is_ended() {
                self.clear_plan_wait();
            }
            if let Some(stuck) = stuck {
                self.stuck(stuck);
            }
            if let Some(core) = self.sessions.core() {
                if status == AgentStatus::Working {
                    core.net().session_working(&self.session);
                    stuck::wake(&core);
                }
                crate::resources::wake(&core);
                if deferred {
                    self.ask_about_lingering_later();
                } else {
                    crate::orchestration::on_status(&core, &self.session, &status);
                }
                crate::power::sessions_changed(&core);
                crate::update::sessions_changed(&core);
                if status.is_ended() {
                    crate::servers::session_ended(&core, &self.session, run);
                    // Before its browser ends, while its pages still answer.
                    core.net().session_ended(&core, &self.session);
                    crate::browser::session_ended(&core, &self.session);
                    // An ended agent drives its terminals no more.
                    term_tools::session_stopped(&core, &self.session);
                    debug::session_stopped(&core, &self.session);
                }
                if stopped {
                    long_runs::session_stopped(&core, &self.session);
                }
                if let Some(jobs) = cut {
                    background::resume_cut(core, self.session.clone(), jobs);
                }
            }
        }
        changed
    }

    /// Clients hear each change of the hint; a task's lead only what
    /// [`stuck::Change::lead`] says is new to it.
    fn stuck(&self, change: stuck::Change) {
        let stuck::Change { stuck, lead } = change;
        if let (Some(hint), true, Some(core)) = (&stuck, lead, self.sessions.core()) {
            crate::orchestration::on_stuck(&core, &self.session, hint);
        }
        self.sink.emit(AgentsEvent::Stuck {
            session: self.session.clone(),
            stuck,
        });
    }

    pub(crate) fn resolved(&self, ids: Vec<PermissionId>, decision: Decision) {
        for id in ids {
            self.sink.emit(PermissionsEvent::Resolved { id, decision });
        }
    }

    /// Asks a person whether the agent may make the call `tool`, and
    /// waits for the answer. The session shows as waiting meanwhile. A
    /// stopping or ended session is denied without asking. Dropping the
    /// future withdraws the request.
    pub async fn ask(
        &self,
        tool: ToolRequest,
        title: Option<String>,
        reason: Option<PermissionReason>,
    ) -> PermissionAnswer {
        self.ask_seen(tool, title, reason, Seen::Asked).await
    }

    /// [`Self::ask`] for a command Ovra runs for the agent (`run_long`)
    /// that no classifier judged: at Auto it is decided as at Full access
    /// instead of put to the person.
    pub(crate) async fn ask_unseen(
        &self,
        tool: ToolRequest,
        title: Option<String>,
        reason: Option<PermissionReason>,
    ) -> PermissionAnswer {
        self.ask_seen(tool, title, reason, Seen::No).await
    }

    /// [`Self::ask`] for a command Ovra runs for the agent (`run_long`,
    /// `term_open`) whose tool call, command and all, Claude's classifier
    /// let through in its auto mode: at Auto what no rule of the person's
    /// decides runs unasked, as the agent's own Bash call would (ADR 0032,
    /// amendment 2026-12-10).
    pub(crate) async fn ask_passed(
        &self,
        tool: ToolRequest,
        title: Option<String>,
        reason: Option<PermissionReason>,
    ) -> PermissionAnswer {
        self.ask_seen(tool, title, reason, Seen::Passed).await
    }

    async fn ask_seen(
        &self,
        tool: ToolRequest,
        title: Option<String>,
        reason: Option<PermissionReason>,
        seen: Seen,
    ) -> PermissionAnswer {
        if let Some(why) = self
            .outside_research(&tool)
            .or_else(|| self.outside_coordinator(&tool))
            .or_else(|| self.claimed_by_other(&tool))
        {
            let answer = PermissionAnswer::deny(why);
            return self.decided(&tool, answer, DecidedBy::Role).await;
        }
        let hold = self.plan_hold(&tool);
        if hold == plan::Hold::Refuse {
            let answer = PermissionAnswer::deny(Self::plan_refusal());
            return self.decided(&tool, answer, DecidedBy::Role).await;
        }
        if let Some(name) = tool
            .name
            .strip_prefix(crate::orchestration::IDE_TOOL_PREFIX)
        {
            // Ovra's own tools are decided by role and limits, never asked.
            return match self.sessions.core() {
                Some(core) => {
                    // The CLI asks about a call its classifier should judge
                    // only when it would not pass it: a command such a call
                    // carries is not one it passed (ADR 0032, amendment
                    // 2026-12-10).
                    if seen == Seen::Asked && long_runs::classified(&core, &self.session) {
                        let input = |key: &str| tool.input.get(key).and_then(|c| c.as_str());
                        if name == "term_send" {
                            // Only into a terminal whose keys are the
                            // classifier's: the person's own approval
                            // covers the others.
                            let id = input("id")
                                .map(|id| crate::protocol::terminals::TerminalId(id.to_owned()))
                                .filter(|id| core.term_state().unasked(id));
                            let keys: Option<Vec<String>> = tool
                                .input
                                .get("keys")
                                .and_then(|k| serde_json::from_value(k.clone()).ok());
                            let literal = tool
                                .input
                                .get("literal")
                                .and_then(serde_json::Value::as_bool)
                                .unwrap_or(false);
                            if let (Some(id), Some(keys)) = (id, keys) {
                                self.prompted(&blocked::typed_key(&id, &keys, literal));
                            }
                        } else if let Some(command) = input("command") {
                            self.prompted(command);
                        }
                    }
                    let answer =
                        crate::orchestration::decide(&core, &self.session, name, &tool.input);
                    self.decided(&tool, answer, DecidedBy::Role).await
                }
                None => PermissionAnswer::deny("Ovra is shutting down"),
            };
        }
        let judged = seen != Seen::No;
        let (mut decided, full_asks) = match self.policy_and_why_seen(&tool, false, judged) {
            // The CLI asks about a call its classifier should decide only
            // when it would not run it: the person decides (ADR 0032).
            Ok((Some((PolicyAction::Auto, rule)), _))
                if rule == crate::policy::access::CLASSIFIER_RULE && seen == Seen::Asked =>
            {
                (Ok(None), None)
            }
            Ok((decided, why)) => (Ok(decided), why),
            Err(()) => (Err(()), None),
        };
        // Quiet, or a folder rule, without a sandbox: only where links keep
        // the call inside.
        let checked = match &decided {
            Ok(Some((PolicyAction::Auto, rule))) => {
                if rule == crate::policy::quiet::QUIET_RULE || rule == LEAD_READS_RULE {
                    Some(None)
                } else {
                    crate::policy::folders::folder_of(rule).map(|f| Some(PathBuf::from(f)))
                }
            }
            _ => None,
        };
        let leads_out = match checked {
            Some(folder) => !self.stays_inside(&tool, folder).await,
            None => false,
        };
        if leads_out {
            decided = Ok(None);
        }
        // A call some rule asks about, or under an unreadable policy, gets
        // no "Always allow"; nor does one plan first holds, nor one that
        // reaches out of the folder through a link (a rule would not see it).
        let open = matches!(decided, Ok(None)) && hold == plan::Hold::None && !leads_out;
        match decided {
            Ok(Some((PolicyAction::Deny, rule))) => {
                // The hook may have seen the call first (a policy changed
                // between the two).
                self.sessions
                    .direct
                    .tool_answered(&self.session, &tool, false)
                    .await;
                let answer = PermissionAnswer::deny(format!(
                    "The project's policy refuses this ({rule}). Ask the person if it is needed."
                ));
                return self
                    .decided(&tool, answer, DecidedBy::Policy { rule })
                    .await;
            }
            // Plan first puts commands to the person, whatever a rule allows.
            Ok(Some((PolicyAction::Auto, rule))) if hold == plan::Hold::None => {
                let by = DecidedBy::Policy { rule };
                return self.decided(&tool, PermissionAnswer::allow(), by).await;
            }
            // A research session's web search runs on Anthropic's side, and
            // its page reads go through the session's own network (its
            // netproxy, where a sandbox runs): neither touches anything
            // here (ADR 0013). A start with `no_web` never gets this far.
            Ok(None) if WEB_TOOLS.contains(&tool.name.as_str()) && self.is_research() => {
                return self
                    .decided(&tool, PermissionAnswer::allow(), DecidedBy::Role)
                    .await;
            }
            // An ACP agent's read in its research session's read-only work
            // dir: nobody watches a second opinion to answer it.
            Ok(None) if self.reads_own_folder(&tool) => {
                return self
                    .decided(&tool, PermissionAnswer::allow(), DecidedBy::Role)
                    .await;
            }
            // Unreadable policy: ask, never decide on its own.
            _ => {}
        }
        // The policy as it is now: "Also without a sandbox" decides whether
        // a rule is offered at all.
        let mut policy = self
            .sessions
            .core()
            .and_then(|core| core.project_store().policy(&self.project).ok());
        // Full access asks about a tool it does not know: the task's saved
        // rules count for it without saved answers (`Self::policy_and_why`).
        // The "Always asks" list offers no rule at all.
        let offered = full_asks.as_ref().is_none_or(|why| {
            why.always_offered()
                && (crate::policy::mcp_server(&tool.name).is_none() || unknown_tool(why, &tool))
        });
        let unknown = full_asks
            .as_ref()
            .is_some_and(|why| unknown_tool(why, &tool));
        if let Some(policy) = policy.as_mut().filter(|_| unknown) {
            policy.saved_answers = Some(true);
        }
        let wall = match &full_asks {
            Some(crate::policy::full::Asks::Wall { folder }) => Some(folder.clone()),
            _ => None,
        };
        let always = |cwd: Option<&Path>, sandbox: Option<&SandboxReport>| {
            let (Some(policy), Some(cwd)) = (policy.as_ref(), cwd.filter(|_| open && offered))
            else {
                return Offer::default();
            };
            // Another group's project: changes anywhere in it ("Read and
            // write"), never a rule for this one call.
            if let Some(root) = &wall {
                let exact = walls::always(policy, root);
                return Offer {
                    needs_saved_answers: exact.is_some()
                        && !crate::policy::counts_auto(policy, sandbox),
                    exact,
                    ..Offer::default()
                };
            }
            crate::policy::offer::offer(policy, &tool.name, &tool.call, cwd, sandbox)
        };
        let reason = match (hold, full_asks) {
            (plan::Hold::Ask, _) => Some(PermissionReason {
                text: plan::ASKS.to_owned(),
                kind: None,
            }),
            // At full access the agent's own reason ("a variable can't be
            // checked") is not why it asks: the "Always asks" list is.
            (_, Some(why)) => Some(PermissionReason {
                text: why.reason(),
                kind: None,
            }),
            _ => reason,
        };
        self.ask_person(&tool, title, reason, always).await
    }

    /// Puts `tool` to the person and waits for the answer, as [`Self::ask`]
    /// does once no rule decided it; `always` gives the rule "Always
    /// allow" offers, from the session's folder and sandbox.
    pub(crate) async fn ask_person(
        &self,
        tool: &ToolRequest,
        title: Option<String>,
        reason: Option<PermissionReason>,
        always: impl FnOnce(Option<&Path>, Option<&SandboxReport>) -> Offer,
    ) -> PermissionAnswer {
        self.ask_person_by(tool, title, reason, always, false)
            .await
            .0
    }

    /// [`Self::ask_person`], with who answered. With `keep_idle`, an idle
    /// session (a key a background process wants) stays idle while it waits.
    pub(crate) async fn ask_person_by(
        &self,
        tool: &ToolRequest,
        title: Option<String>,
        reason: Option<PermissionReason>,
        always: impl FnOnce(Option<&Path>, Option<&SandboxReport>) -> Offer,
        keep_idle: bool,
    ) -> (PermissionAnswer, DecidedBy) {
        self.ask_person_as(tool, title, reason, always, keep_idle, None)
            .await
    }

    /// [`Self::ask_person_by`]; with `screen` (the note the activity log
    /// keeps), a call a server's screen makes, not the agent: the
    /// session's status and its direct-session tracking stay as they are.
    pub(crate) async fn ask_person_as(
        &self,
        tool: &ToolRequest,
        title: Option<String>,
        reason: Option<PermissionReason>,
        always: impl FnOnce(Option<&Path>, Option<&SandboxReport>) -> Offer,
        keep_idle: bool,
        screen: Option<String>,
    ) -> (PermissionAnswer, DecidedBy) {
        if crate::code::script_would_wait(&self.session) {
            // A script cannot wait for an answer: the agent makes this
            // call itself, where the person can see it.
            let answer = PermissionAnswer::deny(crate::code::NEEDS_THE_PERSON);
            let by = DecidedBy::Role;
            return (self.decided(tool, answer, by.clone()).await, by);
        }
        let tool = tool.clone();
        let mut idle = false;
        let registered = self.sessions.find(&self.session, |s| {
            if s.stopping() {
                return Err(PermissionAnswer::deny("the session was stopped"));
            }
            if s.status().is_ended() {
                return Err(PermissionAnswer::deny("the session ended"));
            }
            idle = screen.is_some() || (keep_idle && *s.status() == AgentStatus::Idle);
            let cwd = s.launch().map(|l| l.cwd);
            let sandbox = s.info().sandbox;
            let offer = always(cwd.as_deref(), sandbox.as_ref());
            Ok(s.permissions.register(
                PermissionRequest {
                    id: PermissionId(String::new()),
                    session: self.session.clone(),
                    project: s.info().project,
                    cwd: cwd.map(|c| c.to_string_lossy().into_owned()),
                    tool: tool.name.clone(),
                    input: tool.input.clone(),
                    call: tool.call.clone(),
                    title,
                    reason,
                    always: offer.exact,
                    always_prefix: offer.prefix,
                    always_refused: offer.refused,
                    always_needs_saved_answers: offer.needs_saved_answers,
                    asked_ms: now_ms(),
                },
                !idle,
            ))
        });
        let (request, answer) = match registered {
            Ok(Ok(registered)) => registered,
            Ok(Err(answer)) => {
                let by = DecidedBy::SessionEnded;
                self.audit_tool_noted(&tool, false, by.clone(), screen.clone())
                    .await;
                return (answer, by);
            }
            Err(_) => {
                let answer = PermissionAnswer::deny("the session ended");
                let by = DecidedBy::SessionEnded;
                self.audit_tool_noted(&tool, false, by.clone(), screen.clone())
                    .await;
                return (answer, by);
            }
        };
        let mut waiting = Waiting {
            host: self,
            id: Some(request.id.clone()),
            settled: false,
            idle,
        };
        let direct = &self.sessions.direct;
        if screen.is_none() {
            direct.tool_waiting(&self.session, &tool).await;
        }
        self.sink
            .emit(PermissionsEvent::Requested(Box::new(request)));
        if !idle {
            self.set_status(AgentStatus::WaitingForApproval);
        }
        let (answer, by, words) = answer.await.unwrap_or_else(|_| {
            (
                PermissionAnswer::deny("the session ended"),
                DecidedBy::SessionEnded,
                None,
            )
        });
        waiting.id = None;
        // Queued at once, so the entry survives the future being dropped.
        let allowed = answer.decision == Decision::Allow;
        // Only the person's own words with a denial (`Answered`).
        let note = match (words.filter(|_| !allowed), &screen) {
            (Some(words), Some(screen)) => Some(format!("{screen}: {words}")),
            (words, screen) => words.or_else(|| screen.clone()),
        };
        let recorded = self.audit_tool_noted(&tool, allowed, by.clone(), note);
        if screen.is_none() {
            direct.tool_answered(&self.session, &tool, allowed).await;
        }
        // Ignored while other requests of the session still wait.
        if !idle {
            self.set_status(AgentStatus::Working);
        }
        waiting.settled = true;
        recorded.await;
        (answer, by)
    }
}

/// The only tools a research session may use (ADR 0013); the runtime offers
/// no others, and the core refuses any other one it is asked about.
pub(crate) const RESEARCH_TOOLS: [&str; 5] = ["Read", "Grep", "Glob", WEB_SEARCH, WEB_FETCH];
const WEB_SEARCH: &str = "WebSearch";
const WEB_FETCH: &str = "WebFetch";
/// The research tools that reach the web, which `no_web` takes away.
const WEB_TOOLS: [&str; 2] = [WEB_SEARCH, WEB_FETCH];
/// What a coordinator may call besides Ovra's own tools: the runtime's
/// `--tools` for it (`agent-runtime`, `launch.rs`). `ToolSearch` loads the
/// schemas of Ovra tools it already has (`docs/specs/tool-groups.md`);
/// `Skill` runs the person's skills (`docs/specs/coordinator-acts.md`).
const COORDINATOR_TOOLS: [&str; 5] = ["Read", "Grep", "Glob", "ToolSearch", "Skill"];
/// A coordinator's `Bash`, besides [`COORDINATOR_TOOLS`]: only for a command
/// that reads (`policy::reads`), unless its task runs at Auto, where it acts.
const COORDINATOR_SHELL: &str = "Bash";
/// What the audit log names as the rule that let a task's lead run a
/// command that only reads.
pub(crate) const LEAD_READS_RULE: &str = "a lead's command that only reads";
/// What an ACP agent may ask to do in a research session, by kind (its
/// calls are named `acp:<kind>`): read, search and think, never run, edit,
/// fetch or call an MCP server's tool (`acp:other`), with or without
/// `no_web` (`docs/specs/second-opinion.md`).
const ACP_RESEARCH_TOOLS: [&str; 3] = ["acp:read", "acp:search", "acp:think"];

impl AgentHost {
    fn is_research(&self) -> bool {
        // A session that is gone is no research session.
        self.sessions
            .find(&self.session, |s| s.info().mode == SessionMode::Research)
            .unwrap_or(false)
    }

    /// Whether `tool` is an ACP agent's read, search or thought in a
    /// research session, on paths inside its work dir only.
    fn reads_own_folder(&self, tool: &ToolRequest) -> bool {
        let Ok(Some(cwd)) = self.sessions.find(&self.session, |s| {
            let info = s.info();
            let research = info.mode == SessionMode::Research && info.agent != AgentKind::Claude;
            research.then(|| s.launch().map(|l| l.cwd)).flatten()
        }) else {
            return false;
        };
        reads_inside(&cwd, tool)
    }

    /// Why a worker's file change is refused because another worker of
    /// its task holds the file on the board (`docs/specs/task-board.md`).
    fn claimed_by_other(&self, tool: &ToolRequest) -> Option<String> {
        if !matches!(
            tool.call.kind,
            ToolKind::Edit | ToolKind::Delete | ToolKind::Move
        ) {
            return None;
        }
        let core = self.sessions.core()?;
        let cwd = self
            .sessions
            .find(&self.session, |s| s.launch().map(|l| l.cwd))
            .ok()
            .flatten()?;
        crate::orchestration::claimed_write(&core, &self.session, &tool.call, &cwd)
    }

    /// Whether this session has Ovra's tools (a task's lead or part), so it
    /// can show a page in the person's Preview (`open_in_ui`).
    fn with_ovra_tools(&self) -> bool {
        self.sessions
            .find(&self.session, |s| {
                s.launch().and_then(|l| l.tools).is_some()
            })
            .unwrap_or(false)
    }

    /// Whether this session is a task's lead that only reads (its task
    /// below Auto, or Claude not in auto mode).
    fn reading_lead(&self) -> bool {
        let unsandboxed = self
            .sessions
            .core()
            .is_some_and(|core| requests::no_working_sandbox(&core));
        self.sessions
            .find(&self.session, |s| {
                let acts = s.auto_mode()
                    && s.info()
                        .access
                        .is_some_and(|l| crate::policy::access::reads_as_auto(l, unsandboxed));
                s.launch().and_then(|l| l.tools) == Some(ToolRole::Coordinator) && !acts
            })
            .unwrap_or(false)
    }

    /// The folders behind the wall between groups for this session, and
    /// the ones Claude's settings add that it works in, placed against
    /// that wall as at launch ([`claude_dirs::through_wall`]).
    fn walled(
        &self,
        core: &crate::Core,
        own: Option<&Path>,
        linked: &[ProjectId],
    ) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let mut walled: Vec<PathBuf> = crate::groups::walled_for(
            core.project_store(),
            &self.project,
            &own.into_iter().collect::<Vec<_>>(),
            linked,
        )
        .into_iter()
        .map(PathBuf::from)
        .collect();
        let added = self
            .sessions
            .find(&self.session, |s| s.claude_dirs())
            .unwrap_or_default();
        let dirs = claude_dirs::through_wall(&added, &mut walled);
        (walled, dirs)
    }

    /// [`Self::walled`] for this session's own project and the projects
    /// joined to its task.
    fn walled_and_dirs(&self, core: &crate::Core) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let own = core.root(&self.project).ok();
        let linked: Vec<ProjectId> = crate::orchestration::linked_projects(core, &self.session)
            .into_iter()
            .map(|(project, _)| project)
            .collect();
        self.walled(core, own.as_deref(), &linked)
    }

    /// Why `tool` is refused, if this session is a task's coordinator and the
    /// tool is not one of [`COORDINATOR_TOOLS`] or Ovra's own. The runtime
    /// gives a coordinator only those (`--tools`); this holds even if an
    /// agent asks for more, since a coordinator runs in the main checkout
    /// with no baseline, so nothing it changed would come up for review.
    /// A lead that runs in Claude's auto mode (its task at Auto, as the
    /// person) acts itself, as the project's Coordinator does there
    /// (`docs/specs/coordinator-acts.md`): its calls go on to the policy.
    /// Its task's level set below Auto takes that away at once: a lead is
    /// not started again for a new level, as its stop would end its parts.
    fn outside_coordinator(&self, request: &ToolRequest) -> Option<String> {
        let tool = request.name.as_str();
        if tool.starts_with(crate::orchestration::IDE_TOOL_PREFIX)
            || COORDINATOR_TOOLS.contains(&tool)
        {
            return None;
        }
        let unsandboxed = self
            .sessions
            .core()
            .is_some_and(|core| requests::no_working_sandbox(&core));
        let Ok((coordinator, cwd)) = self.sessions.find(&self.session, |s| {
            let acts = s.auto_mode()
                && s.info()
                    .access
                    .is_some_and(|l| crate::policy::access::reads_as_auto(l, unsandboxed));
            let launch = s.launch();
            let coordinator = launch.as_ref().and_then(|l| l.tools) == Some(ToolRole::Coordinator);
            (coordinator && !acts, launch.map(|l| l.cwd))
        }) else {
            // Fails closed: a session that is gone runs nothing.
            return Some("The session has ended.".to_owned());
        };
        // A command that only reads named files inside its folder, at every
        // level.
        let reads = tool == COORDINATOR_SHELL
            && request.call.kind == ToolKind::Execute
            && cwd.is_some_and(|cwd| {
                request
                    .call
                    .command
                    .as_deref()
                    .is_some_and(|c| crate::policy::reads::reads_named(&cwd, c))
            });
        (coordinator && !reads).then(|| {
            "A coordinator only reads the project (files, and commands that only read such as \
             git status, git log or git diff, naming files without globs; search contents with \
             Grep) and hands the work to its parts; ask a part to do this. It runs other \
             commands itself only where its task is at Auto and Claude runs in auto mode."
                .to_owned()
        })
    }

    /// Why `tool` is refused, if this is a research session and the tool is
    /// not one of [`RESEARCH_TOOLS`].
    fn outside_research(&self, request: &ToolRequest) -> Option<String> {
        let tool = request.name.as_str();
        let Ok((research, no_web, acp)) = self.sessions.find(&self.session, |s| {
            let info = s.info();
            (
                info.mode == SessionMode::Research,
                info.no_web,
                info.agent != AgentKind::Claude,
            )
        }) else {
            // Fails closed: a session that is gone runs nothing.
            return Some("The session has ended.".to_owned());
        };
        let allowed = if acp {
            // A search with no place to search in is a web search.
            ACP_RESEARCH_TOOLS.contains(&tool)
                && !(no_web && tool == "acp:search" && request.call.paths.is_empty())
        } else {
            RESEARCH_TOOLS.contains(&tool) && !(no_web && WEB_TOOLS.contains(&tool))
        };
        (research && !allowed).then(|| {
            let can = if no_web {
                "only reads the project"
            } else {
                "only reads the project and the web"
            };
            format!(
                "A research session {can}; {tool} is not available. Put what should change \
                 in your report instead."
            )
        })
    }
}

/// Whether `tool`, an ACP research session's call, only reads, searches or
/// thinks inside `cwd`: a read or search names where, every path inside,
/// without `..`, a drive or a root of its own. Only a convenience in front
/// of the sandbox, which keeps the work dir read-only and is the boundary:
/// links are not resolved here.
fn reads_inside(cwd: &Path, tool: &ToolRequest) -> bool {
    use std::path::Component;
    let name = tool.name.as_str();
    if !ACP_RESEARCH_TOOLS.contains(&name) {
        return false;
    }
    let paths = &tool.call.paths;
    if name != "acp:think" && paths.is_empty() {
        return false;
    }
    paths.iter().all(|p| {
        let p = Path::new(p);
        let (inside, rest) = match p.strip_prefix(cwd) {
            Ok(rest) => (true, rest),
            Err(_) => (!p.is_absolute(), p),
        };
        inside
            && rest
                .components()
                .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
    })
}

/// A tool call as a runtime passes it to the core ([`AgentHost::ask`],
/// [`AgentHost::before_tool`]): the agent's own name and input, and what
/// they mean in shared terms. The runtime maps its tools; the core decides
/// on `call`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolRequest {
    pub name: String,
    pub input: serde_json::Value,
    pub call: ToolCall,
    /// The text an `edit` call writes (a file's new content, or what
    /// replaces a part of it), whose hash the audit log keeps. Never sent
    /// to clients or kept in transcripts.
    pub written: Option<String>,
}

/// What the project's policy says about a tool call before it runs
/// ([`AgentHost::before_tool`]).
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use = "a deny or ask from the project's policy must reach the CLI"]
pub enum BeforeTool {
    /// No deny or ask rule matches: the CLI decides as usual.
    Proceed,
    /// The person is asked, even if the user's settings allow the call.
    Ask(String),
    /// Refused, for this reason.
    Deny(String),
    /// A command that runs without a question, inside the sandbox: the
    /// runtime wraps it and refuses it if it cannot
    /// (`AgentSpec::contain_commands`), with the task's grants added to
    /// its boundary.
    Contain(Vec<crate::protocol::agents::BoundaryGrant>),
}

/// Withdraws the request when the agent stops waiting before it is answered
/// (the [`AgentHost::ask`] future is dropped, e.g. the agent cancelled it),
/// and shows the session working again if it stops after the answer but
/// before that.
struct Waiting<'a> {
    host: &'a AgentHost,
    id: Option<PermissionId>,
    settled: bool,
    /// The session was idle when asked: it stays so.
    idle: bool,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        match self.id.take() {
            Some(id) => {
                if self.host.sessions.permissions.withdraw(&id) {
                    self.host.resolved(vec![id], Decision::Deny);
                    if !self.idle {
                        self.host.set_status(AgentStatus::Working);
                    }
                }
            }
            None if !self.settled && !self.idle => {
                self.host.set_status(AgentStatus::Working);
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests;

/// The level `session`'s calls are decided at now: its task's level read
/// as [`decided_level`] reads it (as `AgentHost::policy_and_why` does), or
/// its project's own without one. `None` for a session that is gone.
pub(crate) fn decides_at(core: &crate::Core, session: &SessionId) -> Option<AccessLevel> {
    let (access, project, auto_mode) = core
        .sessions()
        .find(session, |s| {
            let info = s.info();
            (info.access, info.project, s.auto_mode())
        })
        .ok()?;
    decided_level(access, auto_mode, requests::no_working_sandbox(core)).or_else(|| {
        let policy = core.project_store().policy(&project).ok()?;
        Some(crate::policy::access::level(&policy))
    })
}

/// The level a session's calls are decided at: `access`, but Auto for a
/// level that reads as it (`policy::access::reads_as_auto`) while the
/// agent runs in Claude's auto mode (`auto_mode`, as its first line said),
/// where this computer has no working sandbox (`no_sandbox`) for Edit
/// files and Work alone. Asked of the computer, not of the run: a part
/// lowered from Full access to Edit files still runs in auto mode outside
/// the sandbox until it starts again, and its level's rules hold
/// meanwhile. Without auto mode a level keeps its own rules.
fn decided_level(
    access: Option<AccessLevel>,
    auto_mode: bool,
    no_sandbox: bool,
) -> Option<AccessLevel> {
    access.map(|level| {
        if auto_mode && crate::policy::access::reads_as_auto(level, no_sandbox) {
            AccessLevel::Auto
        } else {
            level
        }
    })
}

/// Who judged a call before [`AgentHost::ask_seen`] decides it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Seen {
    /// The agent's own call, which the CLI asks about: in Claude's auto
    /// mode only when its classifier would not run it.
    Asked,
    /// A command Ovra runs for the agent, judged by no classifier.
    No,
    /// A command Ovra runs for the agent, whose tool call Claude's
    /// classifier let through.
    Passed,
}

/// Whether full access asks about `tool` only because it is another MCP
/// server's tool Ovra does not know: the one question a saved rule
/// answers at Full access without saved answers on.
fn unknown_tool(why: &crate::policy::full::Asks, tool: &ToolRequest) -> bool {
    *why == crate::policy::full::Asks::Unknown
        && tool.call.kind == ToolKind::Other
        && crate::policy::mcp_server(&tool.name).is_some()
}
