//! `agents.*`: agent sessions, their messages and their state.

use serde::{Deserialize, Serialize};

use super::context::{ContextItem, ContextWarning};
use super::levels::{AgentContext, AgentEffort, Level, LevelPick, TaskLevels};
use super::policy::AccessLevel;
use super::projects::ProjectId;
use super::review::ReviewId;

/// Assigned by the core when a session starts.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionId(pub String);

/// Which agent runs the session: a provider (ADR 0011). One variant per
/// provider an adapter knows, so code that must treat providers apart
/// does not compile until it does.
/// The default is what settings and sessions saved before ADR 0011 ran
/// with.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    /// The user's installed Claude Code (ADR 0006).
    #[default]
    Claude,
    /// The user's installed Gemini CLI, over ACP (`docs/specs/more-agents.md`).
    Gemini,
    /// The user's installed Codex, through Zed's `codex-acp`, over ACP.
    Codex,
    /// A Claude cloud session that the user's installed Claude Code starts
    /// with `--cloud`; its work comes back as a branch (ADR 0035).
    ClaudeCloud,
}

/// A provider the runtime can start sessions of, and what it can do
/// (`agents.providers`, ADR 0011).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderInfo {
    pub id: AgentKind,
    /// What the UI calls it, such as `Claude`.
    pub name: String,
    pub capabilities: Capabilities,
    /// What its sessions can do when they start in a terminal instead
    /// (`agents.set_terminal`, `docs/specs/claude-terminal-fallback.md`);
    /// `None`: it has no terminal start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<Capabilities>,
}

/// What a provider's sessions can do. The core refuses what one cannot
/// serve, and the UI leaves out what it cannot do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    /// Asks before each tool call that needs a person's approval.
    pub approvals: bool,
    /// Ovra's policies hold even in modes that skip approvals (a hook);
    /// without it the agent alone decides when to ask.
    pub enforced_policy: bool,
    /// Reaches Ovra's IDE tools (coordinator, workers, servers, browser).
    pub ide_tools: bool,
    /// Can run as a read-only coordinator.
    pub read_only_role: bool,
    /// Continues an ended session (`agents.resume`).
    pub resume: bool,
    /// Branches a session into a new one.
    pub fork: bool,
    /// Stops a turn and stays alive (`agents.interrupt`).
    pub interrupt: bool,
    /// Streams the text it is writing (`agents.text_delta`).
    pub text_deltas: bool,
    /// Reports its subagents' messages.
    pub subagents: bool,
    /// Reports tokens used.
    pub usage: bool,
    /// Reports what a turn cost.
    pub cost: bool,
    /// Says who pays (`agents.billing`).
    pub billing: bool,
    /// Runs accounts with configuration folders of their own.
    pub accounts: bool,
    /// Sees images sent with a message (pasted screenshots).
    #[serde(default)]
    pub images: bool,
    /// Without [`Self::enforced_policy`], still works in the project's
    /// folder once the project's switch lets it (the `AgentsInFolder`
    /// rule): only its own asking holds it there.
    #[serde(default)]
    pub folder_when_allowed: bool,
}

/// Where the agent works (ADR 0005).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionMode {
    /// In the project's main checkout; at most one per project.
    Direct,
    /// In its own git worktree (phase 3).
    Isolated,
    /// Reads the main checkout and searches the web, changes nothing; has
    /// its own cap (ADR 0013).
    Research,
}

/// The Claude model a session asks for, as `claude --model` takes it
/// (`docs/specs/task-commands.md`). Closed set: nothing else reaches the
/// command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentModel {
    Opus,
    Sonnet,
    Haiku,
    /// Above Opus; on some plans only with usage credits, so a session
    /// that cannot run it goes on on Opus.
    Fable,
}

impl AgentModel {
    /// The alias `claude --model` takes.
    pub fn alias(self) -> &'static str {
        match self {
            Self::Opus => "opus",
            Self::Sonnet => "sonnet",
            Self::Haiku => "haiku",
            Self::Fable => "fable",
        }
    }
}

/// The state of a session. Closed set: the UI shows exactly these.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AgentStatus {
    /// The project already has as many agents working as it may
    /// ([`AgentCapacity::limit`]); the agent starts when one finishes.
    Queued,
    /// A worker's worktree is being prepared (`.worktreeinclude` and the
    /// setup steps of `.ovra/worktree.json`, `docs/specs/worktree-setup.md`);
    /// the agent starts when that is done. Counts as working for the cap.
    /// `Worker::setup` has the step and its log.
    Preparing,
    /// The agent process is starting.
    Starting,
    /// The agent is working on a turn.
    Working,
    /// The agent waits for a person to answer a permission request.
    WaitingForApproval,
    /// The turn is done; the agent waits for the next message.
    Idle,
    /// The session ended normally or was stopped.
    Stopped,
    /// The session ended with an error.
    Failed { message: String },
}

impl AgentStatus {
    /// Stopped and failed sessions take no more messages.
    pub fn is_ended(&self) -> bool {
        matches!(self, Self::Stopped | Self::Failed { .. })
    }
}

/// The kinds of work a task can be, for its icon in the task list: the
/// agent that names a task picks one, the person can change it. "other"
/// fits anything else. The UI draws one icon per word (`ui/src/list/kinds.ts`).
pub const TASK_KINDS: &[&str] = &[
    "feature",
    "improve",
    "bug",
    "refactor",
    "cleanup",
    "remove",
    "upgrade",
    "migration",
    "deps",
    "research",
    "question",
    "plan",
    "idea",
    "review",
    "tests",
    "docs",
    "writing",
    "release",
    "deploy",
    "build",
    "ci",
    "git",
    "merge",
    "settings",
    "config",
    "scripts",
    "code",
    "types",
    "speed",
    "memory",
    "monitoring",
    "logs",
    "security",
    "auth",
    "ui",
    "dashboard",
    "design",
    "styles",
    "text",
    "images",
    "accessibility",
    "translation",
    "mobile",
    "desktop",
    "database",
    "data",
    "api",
    "network",
    "email",
    "notifications",
    "users",
    "payments",
    "chat",
    "schedule",
    "calendar",
    "files",
    "backup",
    "containers",
    "ai",
    "maps",
    "shop",
    "game",
    "math",
    "other",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub id: SessionId,
    pub project: ProjectId,
    pub agent: AgentKind,
    pub mode: SessionMode,
    pub status: AgentStatus,
    /// Short name for lists: the first line of the first prompt, until the
    /// person or the agent names it (`named`).
    pub title: String,
    /// The person named it (`agents.rename`), or the agent did after its
    /// first turn: Ovra no longer names it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub named: bool,
    /// What kind of work it is, one word of `TASK_KINDS`, for its icon in
    /// the task list; `None` until the agent that names it says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The person chose `kind` (`agents.set_kind`): Ovra no longer picks it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kind_chosen: bool,
    /// The sum of every finished turn's usage.
    pub usage: TurnUsage,
    /// Whether `agents.resume` can continue it: it ended and the agent
    /// reported its own id for the conversation.
    #[serde(default)]
    pub resumable: bool,
    /// Who pays for this session's usage, as the agent said when it
    /// started; `None` until then, or if it did not say.
    #[serde(default)]
    pub billing: Option<Billing>,
    /// The sandbox the runtime ran it in; `None` while unknown and for a
    /// session that ran without one (`sandbox_reported` tells them apart).
    #[serde(default)]
    pub sandbox: Option<SandboxReport>,
    /// Whether the runtime reported how it ran the current process: `false`
    /// while it starts. Sessions saved before this field read as `false`;
    /// a `sandbox` that is set counts as reported.
    #[serde(default)]
    pub sandbox_reported: bool,
    /// The Claude account it runs with ([`Account::id`]); `None` for
    /// the default account, and for sessions saved before accounts existed.
    #[serde(default)]
    pub account: Option<String>,
    /// A direct session's files were set back to before this turn (from 1,
    /// as in [`Checkpoint::turn`]): the transcript marks it and the turns
    /// after it as undone. `None` when nothing was gone back.
    #[serde(default)]
    pub undone_from: Option<u32>,
    /// `agents.undo_go_back` can put back what the last go-back restored:
    /// no turn started since.
    #[serde(default)]
    pub can_undo_go_back: bool,
    /// A research session without the web (`WebSearch`, `WebFetch`):
    /// started with `agents.start`'s `no_web`, or given other people's
    /// text since. It only reads the project.
    #[serde(default)]
    pub no_web: bool,
    /// The model it asked for; `None` runs the account's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<AgentModel>,
    /// The effort it asked for; `None` runs the account's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<AgentEffort>,
    #[serde(default, skip_serializing_if = "AgentContext::is_auto")]
    pub context_size: AgentContext,
    /// Who set `model`, `effort` and `context_size`, and why; `None` when
    /// nothing was picked (`docs/specs/model-effort.md`). Boxed: rarely
    /// set, and every response that carries a session carries it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pick: Option<Box<LevelPick>>,
    /// When it was started, in ms since the Unix epoch; `None` for sessions
    /// saved before Ovra kept it.
    #[serde(default)]
    pub started_ms: Option<u64>,
    /// Its latest message or change of status, in ms since the Unix epoch;
    /// `None` for sessions saved before Ovra kept it.
    #[serde(default)]
    pub active_ms: Option<u64>,
    /// Since when it has its `status`, in ms since the Unix epoch, for
    /// "waiting 9 min"; `None` for sessions saved before Ovra kept it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_since_ms: Option<u64>,
    /// Plan first (`docs/specs/plan-first.md`): the agent proposes a plan,
    /// and Ovra refuses its file changes until the person approves it
    /// (`agents.approve_plan`).
    #[serde(default)]
    pub planning: bool,
    /// What the person queued while a turn ran (`agents.queue`), oldest
    /// first: each goes as the next message when a turn ends.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub queue: Vec<QueuedMessage>,
    /// It was working when Ovra last quit or crashed, and has not run
    /// since: `agents.resume_interrupted` continues it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub interrupted: bool,
    /// The person stopped its last turn before it finished (an
    /// `interrupted` message); a new message clears it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub turn_stopped: bool,
    /// Its turn had finished when Ovra last quit, or when the next task
    /// took its folder: it is `Stopped` only for that, so it reads as a
    /// finished turn, not as one the person stopped. Cleared once it runs
    /// again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub idle_at_quit: bool,
    /// It runs in a terminal (`docs/specs/claude-terminal-fallback.md`):
    /// the agent asks there, not through Ovra.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub terminal: bool,
    /// Why it may be stuck, while it works; `None` when it looks fine
    /// (`agents.stuck` sends changes).
    /// Boxed: most sessions have none, and `SessionInfo` travels in many
    /// replies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stuck: Option<Box<Stuck>>,
    /// When Ovra continues it by itself, in ms since the Unix epoch: its
    /// last turn hit the plan's usage limit, which resets then. `None` when
    /// nothing waits; a message from the person, a stop or
    /// `agents.cancel_plan_wait` clears it (`agents.plan_wait` sends
    /// changes). Not kept across restarts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_wait_ms: Option<u64>,
    /// `plan_wait_ms` waits for a passing failure of the service (busy,
    /// timed out, cut off) instead of the plan's limit: Ovra tries the turn
    /// again then.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wait_retry: bool,
    /// The name of the schedule that started it (ADR 0017); `None` for a
    /// person's start. A boxed `str`: `SessionInfo` is near clippy's
    /// size limit for the responses that carry it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule: Option<Box<str>>,
    /// What it is doing now, while it works: the latest tool call of its
    /// turn that has no result yet. `None` between calls, once the turn
    /// ended, and for a session that does not work; never stored
    /// (`agents.activity` sends changes, `agents.status` carries it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<Box<Activity>>,
    /// Its task's access level, which decides its calls (ADR 0019): as
    /// started (`agents.start`, `orchestration.start`; a coordinator's
    /// workers get their coordinator's) or set since (`agents.set_access`).
    /// `None` only for a session started before levels: the project's level
    /// for new tasks, as it is at each call. A new session always has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<AccessLevel>,
    /// What the agent left running in the background (a command it started
    /// with `run_in_background`, a background subagent), oldest first.
    /// While any runs, the task is not done: the agent goes on by itself
    /// once each ends. `agents.background` sends changes; kept only so the
    /// next run of Ovra can tell the agent what its quit cut.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub background: Vec<BackgroundJob>,
    /// What the person let its task use beyond the task's boundary
    /// (`agents.grant`, `docs/specs/task-boundary.md`), shared by the
    /// task's sessions as the access level is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub grants: Vec<BoundaryGrant>,
    /// What else the person agreed its task does without asking, in an
    /// accepted agreement (`agents.agree`, `docs/specs/agreements.md`),
    /// shared by the task's sessions as its grants are.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agreed: Vec<Agreed>,
}

/// An item of an accepted agreement that is not a folder or a site: those
/// are grants and the browser's sites (`SessionInfo::agreed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "key", rename_all = "snake_case", deny_unknown_fields)]
pub enum Agreed {
    /// One of Ovra's tools that otherwise asks the person first.
    OvraTool { name: AgreedTool },
    /// Pushes to the part's own branch (`ovra/<task>/<name>`) through
    /// Ovra's `push`.
    PushBranch,
}

/// Ovra's tools that ask the person before they act, which an agreement
/// may let run unasked: a closed list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgreedTool {
    /// Installs the part's own build in the simulator, outside the sandbox.
    SimulatorInstall,
    /// Launches the part's own build in the simulator, outside the sandbox.
    SimulatorLaunch,
}

/// A folder or file the person let a task read, or write, beyond its
/// boundary (`SessionInfo::grants`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundaryGrant {
    /// Absolute.
    pub path: String,
    /// Writable too, not only readable.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub write: bool,
}

/// One piece of work a session left running in the background
/// (`SessionInfo::background`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundJob {
    /// The agent's own id for it.
    pub id: String,
    /// What it runs, in the agent's words (a command's description).
    pub description: String,
    pub kind: BackgroundKind,
    /// When Ovra first saw it, in ms since the Unix epoch.
    pub started_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundKind {
    /// A shell command: `agents.background_output` reads its output.
    Command,
    /// A subagent working on its own.
    Agent,
    /// A watch the agent set to wake it on an event (its `Monitor` tool):
    /// it waits, it does no work, so its session is not busy while it runs.
    /// `agents.background_output` reads what it saw.
    Watch,
}

impl BackgroundKind {
    /// It does work the task waits for: anything but a watch.
    pub fn works(self) -> bool {
        self != Self::Watch
    }
}

/// The end of a background command's output (`agents.background_output`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundOutput {
    /// The last few KiB the command wrote, as plain text.
    pub output: String,
    /// `output` is only the end of a longer output.
    pub truncated: bool,
}

/// The tool call a session is on now (`SessionInfo::activity`): enough for
/// one line such as "Editing src/a.rs", without the call's input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Activity {
    /// The agent's own tool name.
    pub name: String,
    pub call: ToolCall,
}

/// Why a working session may be stuck (`docs/specs/stuck-and-resume.md`).
/// Only a hint: Ovra never stops an agent for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Stuck {
    /// The same tool call got the same result `times` times this turn.
    Repeating {
        /// The agent's own tool name.
        name: String,
        call: ToolCall,
        times: u32,
    },
    /// The last `times` tool calls all failed.
    Failing { times: u32 },
    /// Nothing came from the agent for `minutes` minutes while it worked.
    Silent { minutes: u32 },
    /// `steps` tool calls that repeat an earlier call, and `tokens` tokens
    /// of finished turns that made no new call, since a session whose work
    /// is to change files last changed one.
    Spinning { steps: u32, tokens: u64 },
}

/// A message that waits for the running turn to end (`agents.queue`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueuedMessage {
    /// Chosen by the core, unique within the session.
    pub id: u32,
    /// The person's text, without the `@` context that goes with it.
    pub text: String,
}

/// A session `agents.history` found (`docs/specs/task-history.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub session: SessionInfo,
    /// The line of the conversation around the first match; `None` when the
    /// title or the project's name matched, or nothing was searched for.
    pub snippet: Option<Snippet>,
}

/// A conversation of the person's own with the agent in a project's main
/// checkout, kept by the agent and not started by Ovra: one from a
/// terminal (`docs/specs/terminal-sessions.md`). Only what names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalConversation {
    /// The agent's own id of the conversation.
    pub id: String,
    /// Its name, or the start of its first message.
    pub title: String,
    /// When it last changed, Unix milliseconds.
    pub active_ms: u64,
}

/// The most conversations `agents.from_terminal` answers with.
pub const TERMINAL_CONVERSATIONS_LIMIT: usize = 20;

/// How a runtime hands the core a picture a tool answered with (a `Read`
/// of a PNG, a frame of a video): one line of a tool result's `output`,
/// this, then the picture in base64. The core keeps the picture with the
/// session's screenshots and puts `{"shot":N}` in the line's place, so
/// the person sees what the agent looked at; no transcript or client ever
/// holds the line itself.
pub const RESULT_IMAGE: &str = "\u{1}ovra-image:";

/// A piece of a message, with the match marked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snippet {
    pub text: String,
    /// The first matched word's range in `text`, in UTF-16 code units.
    pub from: u32,
    pub to: u32,
}

/// A turn of a direct session whose files can be set back to how they
/// were before it (`docs/specs/checkpoints.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Checkpoint {
    /// The turn's number in the session, from 1.
    pub turn: u32,
    /// When the turn's message was sent, in milliseconds since the Unix
    /// epoch.
    pub at_ms: u64,
    /// The first line of the turn's message.
    pub message: String,
    /// How many files differ between before and after the turn.
    pub files_changed: u32,
}

/// How many agents of a project work at once, of how many it may run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentCapacity {
    /// Sessions that do work now: direct sessions and workers that have not
    /// ended. Coordinators only plan and wait for their workers, and a
    /// worker that asked for review waits idle for the person: neither
    /// counts.
    pub working: u32,
    /// The most that may work at once.
    pub limit: u32,
    /// Sessions waiting for a free place (`queued`), and workers still
    /// being set up to wait.
    pub queued: u32,
    /// Research sessions that work now (ADR 0013): counted apart from
    /// `working`, against `research_limit`.
    #[serde(default)]
    pub research_working: u32,
    #[serde(default)]
    pub research_limit: u32,
    /// The waiting sessions, in the order they start.
    #[serde(default)]
    pub waiting: Vec<SessionId>,
}

/// Tokens and cost of one turn, as the agent reports them, or their sum.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Estimated cost in millionths of a US dollar, if the agent reports one.
    pub cost_micro_usd: Option<u64>,
    /// How much of its context the conversation fills after the turn, in
    /// tokens, and how much the model holds, if the agent says. A sum of
    /// turns keeps the latest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    /// Tokens its subagents (Claude's in-process helpers) read and wrote,
    /// on top of `input_tokens` and `output_tokens`, if the agent says.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub helper_tokens: u64,
    /// How long the turn ran, in ms, if the agent says.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub busy_ms: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// What fills a running session's context now, by part, as the agent
/// counts it (`agents.context`; Claude's `/context`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextBreakdown {
    /// Tokens the conversation fills.
    pub used: u64,
    /// Tokens the model holds.
    pub window: u64,
    /// Each part, in the agent's order and words: the ones that fill the
    /// context, then the room kept for compacting and what is left free.
    pub parts: Vec<ContextPart>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextPart {
    /// The agent's own name for it ("Messages", "MCP tools").
    pub name: String,
    pub tokens: u64,
    pub kind: ContextPartKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextPartKind {
    /// Fills the context.
    Used,
    /// Kept free so the conversation can be compacted.
    Buffer,
    /// Still free.
    Free,
}

/// One usage window of the person's plan (`agents.plan_usage`): how much of
/// it is used and when it starts again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanWindow {
    /// "5 hours", "Week", "Week, Opus" or a model's own weekly window.
    pub name: String,
    /// Share used, 0 to 100.
    pub used_percent: u32,
    /// When it resets, ms since the Unix epoch, if the plan says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at_ms: Option<u64>,
}

/// Who wrote a message an agent was sent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageFrom {
    /// The person: a prompt, a reply or a review comment.
    Person,
    /// The task's coordinator: a worker's task or a `send_message`.
    Coordinator,
    /// Ovra itself, in its own words (a note that a worker's review was
    /// decided, for example).
    Ovra,
    /// Saved before Ovra recorded who wrote a message: never shown as the
    /// person's.
    #[default]
    Unknown,
}

/// A session's transcript (`agents.transcript`). Replies and events travel
/// apart, so a message can arrive both here and as an `agents.message`
/// afterwards: `seq` tells them apart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionTranscript {
    /// The messages kept, oldest first.
    pub messages: Vec<AgentMessage>,
    /// The number of the last of them (`agents.message`'s `seq`); 0 when empty.
    pub seq: u64,
}

/// One entry of a session transcript. Agent-neutral: each runtime maps its
/// own messages to these.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AgentMessage {
    UserText {
        text: String,
        /// Who wrote it: a person decides on approvals by what *they* asked.
        #[serde(default)]
        from: MessageFrom,
        /// When Ovra got it, ms since the Unix epoch; none in transcripts saved before.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at_ms: Option<u64>,
    },
    AssistantText {
        text: String,
        /// Set when a subagent wrote it: the tool call that started the subagent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
        /// When Ovra got it, ms since the Unix epoch; none in transcripts saved before.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at_ms: Option<u64>,
    },
    ToolUse {
        id: String,
        /// The agent's own name and input, for display and the audit log.
        name: String,
        input: serde_json::Value,
        /// What the call does in shared terms. Transcripts saved before
        /// Ovra recorded it load as `other`.
        #[serde(default)]
        call: ToolCall,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
    },
    ToolResult {
        tool_use_id: String,
        /// What the tool answered. A picture in it is a line `{"shot":N}`:
        /// the core keeps the picture as the agent's screenshot N (a
        /// runtime hands it over as a [`RESULT_IMAGE`] line).
        output: String,
        is_error: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
    },
    /// The end of a turn.
    TurnEnd {
        usage: TurnUsage,
        /// Where the agent's conversation stood at the turn's end, so a
        /// later go-back can continue from it (`docs/specs/rewind.md`);
        /// none from runtimes that cannot, and in transcripts saved before.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        point: Option<ResumePoint>,
    },
    /// The person stopped the turn before it finished (an interrupt); no
    /// failure. The turn's end follows.
    Interrupted,
    /// The agent summarized the conversation so far to make room in its
    /// context: details from before this point may be gone.
    Compacted {
        /// Whether the agent did it on its own or a person asked (`/compact`).
        trigger: CompactTrigger,
        /// How many tokens the context held before, if the agent says.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tokens_before: Option<u64>,
    },
    /// The agent started a new conversation in the same process (`/clear`,
    /// or leaving plan mode with a fresh context): it remembers nothing
    /// from before this point.
    Cleared,
    /// Ovra stopped `program`, a process in the agent's tree that waited
    /// `seconds` for keys at a terminal nobody has
    /// (`docs/specs/stuck-commands.md`); the agent is told too.
    CommandStopped {
        program: String,
        seconds: u32,
    },
    /// What the agent's process started with; recorded at each start and
    /// whenever it changes, so sessions can be compared later.
    Started {
        passport: SessionPassport,
    },
    Error {
        message: String,
    },
    /// The turn failed because the account's plan reached its usage limit,
    /// which resets at `resets_at_ms` (ms since the Unix epoch). Ovra
    /// continues the session by itself then (`SessionInfo::plan_wait_ms`).
    PlanLimit {
        resets_at_ms: u64,
        /// The agent's own words about it.
        message: String,
    },
    /// The person changed the words of their own message `back` places
    /// before this one (`docs/specs/edit-message.md`); the latest edit has
    /// the last word. The agent got a note saying so.
    Edited {
        back: u32,
        text: String,
    },
    /// The person went back to before turn `turn` (`docs/specs/rewind.md`):
    /// its files were set back, and the next run of the agent continues
    /// its conversation from `point` (none: a new conversation). `kept`:
    /// no point was known, so the conversation goes on as it was, with a
    /// note.
    WentBack {
        turn: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        point: Option<ResumePoint>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        kept: bool,
    },
    /// The person undid the last go-back: its files came back, and the
    /// conversation goes on as it was before it.
    WentBackUndone,
    /// A reaction to the message `back` places before this one: the
    /// person's to the agent's text, or the agent's to a message it got
    /// (`docs/specs/reactions.md`). `off`: the reaction was taken back.
    /// Counting back keeps the target when the oldest messages go.
    Reacted {
        back: u32,
        emoji: String,
        by: ReactedBy,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        off: bool,
    },
}

/// A place in the agent's own conversation: its id and the id of its
/// reply there, which a run can be continued from (`claude --resume
/// <conversation> --resume-session-at <message>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumePoint {
    pub conversation: String,
    pub message: String,
}

/// Who reacted to a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReactedBy {
    Person,
    Agent,
}

/// One reaction to a line of the Coordinator's conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reaction {
    pub emoji: String,
    pub by: ReactedBy,
}

/// Why an agent compacted its context.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompactTrigger {
    /// Someone asked for it (`/compact`).
    Manual,
    /// The context was full, and a trigger Ovra does not know yet.
    #[default]
    #[serde(other)]
    Auto,
}

/// What an agent's process really ran with, as the agent and the runtime
/// reported it when it started (the "session passport"). Fields an agent
/// does not report stay empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionPassport {
    /// The agent's own version, such as Claude Code's `2.1.331`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// The model it runs, by the agent's own name for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The instruction files it reads at the start (`CLAUDE.md`, ...),
    /// relative to its folder; a file in the account's folder starts with `~/`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<String>,
    /// The project's own MCP servers and how each one started (Ovra's own
    /// tools are left out).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub servers: Vec<PassportServer>,
    /// The commands and skills a message can start with (`/name`), by name
    /// without the slash; the ones that work only in the agent's own
    /// terminal are left out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<String>,
}

/// One MCP server in a [`SessionPassport`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PassportServer {
    pub name: String,
    /// The agent's own word, such as `connected` or `failed`.
    pub status: String,
}

/// What a tool call does, in the terms every agent shares (ADR 0011): the
/// runtime maps its own tool names and inputs to these, and shared code
/// (policies, direct mode, the audit log, approvals, the transcript) reads
/// them next to the raw name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCall {
    pub kind: ToolKind,
    /// The files the call reads or changes, as the agent wrote them
    /// (absolute, or relative to the session's folder).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    /// The shell command an `execute` call runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The URL a `fetch` call reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

/// A tool call's kind: ACP's list, plus `subagent` for a call that starts a
/// helper agent, whose own calls follow with it as their `parent`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolKind {
    Read,
    Edit,
    Delete,
    Move,
    Search,
    Execute,
    Think,
    Fetch,
    Subagent,
    /// Anything else, and a kind Ovra does not know yet.
    #[default]
    #[serde(other)]
    Other,
}

/// Whether an agent can run on this machine, and what to do if not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSetup {
    /// The executable the user chose; `None` searches the usual places.
    pub path: Option<String>,
    /// The executable that was checked, if one was found.
    pub executable: Option<String>,
    /// Its version, if it could be read.
    pub version: Option<String>,
    pub state: SetupState,
    /// Where usage is billed, when the agent says.
    #[serde(default)]
    pub billing: Option<Billing>,
    /// `ANTHROPIC_API_KEY` is set for agents, which makes Claude Code bill
    /// that key instead of a subscription.
    #[serde(default)]
    pub api_key_in_env: bool,
    /// How to install the program on the machine the core runs on, when it
    /// is not found and the runtime knows one way: one command for this OS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install: Option<InstallHint>,
}

/// One install command and the terminal to paste it in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallHint {
    pub terminal: InstallTerminal,
    pub command: String,
}

/// Where the install command runs. Closed set: the UI says how to open each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallTerminal {
    /// Terminal on a Mac.
    MacTerminal,
    /// Any terminal (Linux and other Unix systems).
    Terminal,
    /// Windows PowerShell.
    Powershell,
}

/// How the runtime actually ran a session (`AgentHost::sandboxed`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxReport {
    /// The sandbox's name, such as `bubblewrap`.
    pub name: String,
    pub network: SandboxNetwork,
    /// What the sandbox does not cover, each a short phrase such as
    /// `DNS lookups`. Reports saved before the field read as none.
    #[serde(default)]
    pub gaps: Vec<String>,
}

/// What a sandboxed session can reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxNetwork {
    Blocked,
    /// Only through the session's netproxy.
    Proxy,
    /// Not limited: the platform cannot.
    Open,
}

/// Who pays for an agent's usage. Closed set: the UI explains each one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Billing {
    /// The user's Claude plan.
    Subscription,
    /// An Anthropic API key.
    ApiKey,
    /// A cloud provider's account, such as `bedrock` or `vertex`.
    Cloud { provider: String },
}

/// What stands between the user and a working agent. Closed set: the UI
/// explains each one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SetupState {
    /// Found, supported and signed in.
    Ready,
    /// Not at the chosen path, on `PATH` or where installers put it.
    NotFound,
    /// Older than the tested range: the user should update it.
    Outdated { minimum: String },
    /// Newer than this build of Ovra supports: the user should update Ovra.
    TooNew { below: String },
    /// Installed but not signed in.
    SignedOut,
    /// The sandbox keeps agents from the keychain, so sandboxed agents
    /// keep their login in a file, and this account has none yet
    /// (`docs/specs/sandbox-sign-in.md`): `agents.sign_in` fixes it.
    /// Agents do not start in the sandbox until then.
    SignedOutInSandbox,
    /// Found but could not be checked.
    Broken { message: String },
}

/// Agent settings the user chose, kept across restarts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentSettings {
    /// Absolute path of the `claude` executable; `None` searches for it.
    pub claude_path: Option<String>,
    /// Absolute paths of the other providers' executables the user chose;
    /// a provider not listed is searched for.
    pub paths: std::collections::BTreeMap<AgentKind, String>,
    /// The Claude accounts the user added. The default account is
    /// [`Account::default_account`] unless an entry with its id
    /// renames it.
    pub accounts: Vec<Account>,
    /// The account ([`Account::id`]) every project's sessions start with
    /// when neither the session nor the project chose one; `None` is
    /// [`DEFAULT_ACCOUNT`], not chosen yet: the person's picks in projects
    /// choose it (`agents::accounts::settle`).
    pub default_account: Option<String>,
    /// Each project's account ([`Account::id`]) for sessions started
    /// without one, over [`Self::default_account`]; a project not listed
    /// uses that.
    pub project_accounts: std::collections::BTreeMap<ProjectId, String>,
    /// How many agents may work at once in all projects together
    /// ([`AgentLimit`]); `None` is the default.
    pub max_working: Option<u32>,
    /// How many research sessions may work at once in one project (ADR
    /// 0013); `None` is the default.
    pub research_limit: Option<u32>,
    /// Whether schedules start agents (ADR 0017); off by default.
    pub schedules_enabled: bool,
    /// The person's schedules of every project, oldest first. A stored
    /// `next_ms` is when the next run is due, also while paused or off.
    /// One that cannot be read is dropped, so it never hides the rest.
    #[serde(deserialize_with = "readable")]
    pub schedules: Vec<super::schedules::Schedule>,
    /// How many schedules were ever made, for their ids.
    pub schedules_made: u64,
    /// Claude sessions start in a terminal, not over `claude -p`
    /// (`docs/specs/claude-terminal-fallback.md`); off by default.
    pub terminal: bool,
    /// Ovra answers a question for the person with its recommendation
    /// after 30 minutes without an answer
    /// (`docs/specs/deferred-questions.md`); off by default.
    pub take_recommended: bool,
    /// The person keeps each task's changes themselves; off by default,
    /// when Ovra keeps them once they are ready and pass
    /// (`docs/specs/auto-keep.md`).
    pub review_each: bool,
    /// How much each project's Coordinator decides alone (ADR 0028); a
    /// project not listed is [`super::coordinator::Decides::Balanced`].
    pub decides: std::collections::BTreeMap<ProjectId, super::coordinator::Decides>,
    /// "Keep a plan" per project (ADR 0034): `true` on, `false` turned
    /// off by the person; a project not listed never had one, and the
    /// Coordinator may start one when the person says yes to its offer.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub plans: std::collections::BTreeMap<ProjectId, bool>,
    /// The person's own agent templates, for every project (ADR 0033).
    /// One that cannot be read is dropped.
    #[serde(deserialize_with = "readable")]
    pub templates: Vec<super::team::Template>,
    /// Who does what in each project (ADR 0033); a project not listed has
    /// no steps set.
    pub team: std::collections::BTreeMap<ProjectId, super::team::Steps>,
    /// How much each project's Coordinator spends; a project not listed
    /// is [`super::team::Pace::Standard`].
    pub pace: std::collections::BTreeMap<ProjectId, super::team::Pace>,
    /// How much of the computer agents use, for every project.
    pub computer: super::team::Computer,
    /// The person's "Builds at once" when not the level's
    /// (`docs/specs/computer-limits.md`); `None` follows the level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub builds_at_once: Option<u32>,
    /// The person's "Simulators" when not the level's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub devices_at_once: Option<u32>,
    /// "Wait when memory is short" turned off; on by default.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub memory_guard_off: bool,
    /// "Name tasks on this computer" turned off; on by default, where the
    /// computer has a model of its own (`docs/specs/on-device.md`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ondevice_names_off: bool,
    /// Minutes before a simulator an agent started is turned off when
    /// idle, `0` never; `None` follows the level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_device_off_min: Option<u32>,
    /// The projects' own simulators that grew are cleaned without asking;
    /// off by default (`docs/specs/computer-limits.md`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sim_auto_clean: bool,
    /// Agents are turned back from making a simulator when their project
    /// has one, and from deleting one; off by default, since a project may
    /// run a simulator pool of its own (`docs/specs/computer-limits.md`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sim_steer: bool,
    /// "On battery: at most N agents at once"; `None` is off, the default
    /// (`docs/specs/computer-limits.md`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub battery_agents: Option<u32>,
    /// With [`Self::battery_agents`] on, builds still run on battery; by
    /// default they wait for mains power.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub battery_builds_run: bool,
    /// The simulators each project's agents keep to reuse.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sim_pool: Vec<PooledSim>,
    /// Projects whose parts may run in Claude's cloud (ADR 0035); off for
    /// every other.
    pub cloud: std::collections::BTreeSet<ProjectId>,
    /// Each project's More settings; a project not listed has the defaults.
    pub more: std::collections::BTreeMap<ProjectId, super::team::More>,
    /// What of the person's own environment agents without a sandbox get
    /// (`docs/specs/person-env.md`).
    #[serde(flatten)]
    pub person_env: PersonEnvSwitches,
    /// Who may raise access past its defaults (ADR 0032, switches).
    #[serde(flatten)]
    pub access_switches: AccessSwitches,
}

/// Two switches for advanced people (`docs/specs/person-env.md`), both off
/// by default: then a session without a sandbox gets the person's
/// environment, except Claude's own login, and the project's keys as their
/// variables.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PersonEnvSwitches {
    /// "Hide my environment from agents": only the sandboxes' allowlist.
    pub hide_env: bool,
    /// "Keys only through the proxy": a key reaches an agent only through
    /// a sandbox's netproxy, never as a variable.
    pub keys_proxy_only: bool,
}

/// Access switches set only at the computer, all off by default (ADR 0032,
/// switches; ADR 0014 and ADR 0016 amendments 2026-12-07).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccessSwitches {
    /// "Change access from the phone" (global): a paired phone sets a
    /// task's level, Bypass too, asked for or not.
    pub phone_access: bool,
    /// "Bypass on this machine": on a remote machine, Bypass as on the
    /// person's own computer; without it, Auto at most.
    pub machine_bypass: bool,
    /// "Run without a sandbox": on a remote machine without a working
    /// sandbox, tasks below Auto run as Auto instead of not at all.
    pub machine_unsandboxed: bool,
}

/// The [`AccessSwitches`] to change; one left out stays as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccessSwitchesChange {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone_access: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine_bypass: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine_unsandboxed: Option<bool>,
}

/// The entries of a list that can be read.
fn readable<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let values = Vec::<serde_json::Value>::deserialize(deserializer)?;
    Ok(values
        .into_iter()
        .filter_map(|v| {
            serde_json::from_value(v)
                .map_err(|e| tracing::warn!("dropped a saved entry that cannot be read: {e}"))
                .ok()
        })
        .collect())
}

/// How many agents may work at once in each project, and the range the
/// person may choose from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentLimit {
    pub limit: u32,
    pub default: u32,
    pub min: u32,
    pub max: u32,
}

impl AgentSettings {
    /// The executable the user chose for `agent`, if any.
    pub fn path(&self, agent: AgentKind) -> Option<&str> {
        match agent {
            AgentKind::Claude => self.claude_path.as_deref(),
            other => self.paths.get(&other).map(String::as_str),
        }
    }

    /// Chooses (or with `None` clears) the executable of `agent`.
    pub fn set_path(&mut self, agent: AgentKind, path: Option<String>) {
        match (agent, path) {
            (AgentKind::Claude, path) => self.claude_path = path,
            (other, Some(path)) => {
                self.paths.insert(other, path);
            }
            (other, None) => {
                self.paths.remove(&other);
            }
        }
    }

    /// Every account, the default one first.
    pub fn all_accounts(&self) -> Vec<Account> {
        let default = self
            .accounts
            .iter()
            .find(|a| a.id == DEFAULT_ACCOUNT)
            .cloned()
            .unwrap_or_else(Account::default_account);
        std::iter::once(default)
            .chain(
                self.accounts
                    .iter()
                    .filter(|a| a.id != DEFAULT_ACCOUNT)
                    .cloned(),
            )
            .collect()
    }

    /// The account `id`, or the default account for `None`.
    pub fn account(&self, id: Option<&str>) -> Option<Account> {
        let id = id.unwrap_or(DEFAULT_ACCOUNT);
        self.all_accounts().into_iter().find(|a| a.id == id)
    }
}

/// The most messages that wait in one session's queue.
pub const MAX_QUEUED: usize = 10;

/// The most entries `agents.history` answers with.
pub const HISTORY_LIMIT: usize = 200;

/// The id of the account that runs `claude` as the user set it up, without
/// a configuration folder of Ovra's choosing.
pub const DEFAULT_ACCOUNT: &str = "default";

/// An account of one provider: for Claude, a Claude Code configuration
/// folder with its own sign-in, settings and transcripts, which `claude`
/// gets as `CLAUDE_CONFIG_DIR` (ADR 0006). Ovra never reads what is
/// inside.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// Whose account it is; accounts saved before ADR 0011 are Claude's.
    #[serde(default)]
    pub provider: AgentKind,
    /// Chosen by the core when the account is added; [`DEFAULT_ACCOUNT`]
    /// for the default one.
    pub id: String,
    /// The user's name for it, such as `Work`.
    pub name: String,
    /// Absolute path of its configuration folder, such as
    /// `/Users/me/.claude-work`; `None` (the default account only): Claude
    /// Code's own choice, `~/.claude` unless the user's environment says.
    #[serde(default)]
    pub config_dir: Option<String>,
}

impl Account {
    pub fn default_account() -> Self {
        Self {
            provider: AgentKind::Claude,
            id: DEFAULT_ACCOUNT.to_owned(),
            name: "Default".to_owned(),
            config_dir: None,
        }
    }
}

/// One account and whether it is ready to run sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountState {
    pub account: Account,
    /// Its `claude`, checked with its folder: found, supported, signed in,
    /// and who pays.
    pub setup: AgentSetup,
}

/// The accounts, with what the user may want to add.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountsOverview {
    /// The default account first.
    pub accounts: Vec<AccountState>,
    /// Configuration folders found on this computer (`~/.claude-*`) that
    /// no account uses yet: suggestions only.
    pub found: Vec<String>,
    /// The asked project's own account, over `default_account`; `None`
    /// when it has none or no project was asked about.
    pub project_account: Option<String>,
    /// The account every project starts with unless it has its own;
    /// `None` for [`DEFAULT_ACCOUNT`].
    #[serde(default)]
    pub default_account: Option<String>,
}

/// The project's own agent configuration, which loads only once the user
/// trusts the project. Agents read the project's instructions (`CLAUDE.md`)
/// either way.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectAgentConfig {
    /// Changes whenever anything that would load changes, including file
    /// contents the items do not show (a skill's script, an env value).
    pub fingerprint: String,
    pub items: Vec<ConfigItem>,
}

/// What a project would load now, next to what the user trusted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectConfigReview {
    pub current: ProjectAgentConfig,
    /// What the user reviewed when they trusted the project; `None` if they
    /// do not trust it. When its fingerprint differs from `current`'s,
    /// sessions run without the project's configuration until the user
    /// trusts it again.
    pub trusted: Option<ProjectAgentConfig>,
}

impl ProjectConfigReview {
    /// Trusted, and nothing changed since.
    pub fn applies(&self) -> bool {
        self.trusted
            .as_ref()
            .is_some_and(|t| t.fingerprint == self.current.fingerprint)
    }
}

/// One kind of configuration found in one file or folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigItem {
    /// Relative to the project root, `/`-separated.
    pub path: String,
    pub kind: ConfigKind,
    /// The specific entries: hook commands, `NAME = value` variables (a
    /// secret-looking value masked to a digest), rules, names.
    pub entries: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigKind {
    /// Commands that run on agent events. Runs code.
    Hooks,
    /// Commands the agent runs to get keys or other values. Runs code.
    Helpers,
    /// Plugins and marketplaces, which can bring hooks and servers. Runs code.
    Plugins,
    /// MCP servers the agent starts: each is a command. Runs code.
    Servers,
    /// Environment variables set for the agent and its tools.
    Env,
    /// Whole tools, anything a shell or interpreter can do, network,
    /// publish or delete commands, or edits outside the project, allowed
    /// without asking: Ovra's approvals no longer see these calls.
    BroadAllowRules,
    /// Tool uses allowed without asking.
    AllowRules,
    /// Other settings.
    Settings,
    /// Custom subagents.
    Agents,
    /// Custom slash commands.
    Commands,
    /// Skills.
    Skills,
    /// A settings file that could not be read or parsed; it may still load.
    Unreadable,
}

impl ConfigKind {
    /// Whether loading this runs commands on the user's machine.
    pub fn runs_code(self) -> bool {
        matches!(
            self,
            Self::Hooks | Self::Helpers | Self::Plugins | Self::Servers
        )
    }
}

/// What an agent has written of its current message so far, with the
/// `seq` of its last `agents.text_delta`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrittenSoFar {
    pub session: SessionId,
    pub text: String,
    pub seq: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum AgentsRequest {
    /// The providers the runtime can start, with their capabilities.
    #[serde(rename = "agents.providers")]
    Providers,
    /// Checks that the agent is installed, supported and signed in.
    #[serde(rename = "agents.setup")]
    Setup { agent: AgentKind },
    /// Sets (or with `null` clears) the executable's path, then checks it.
    #[serde(rename = "agents.set_path")]
    SetPath {
        agent: AgentKind,
        path: Option<String>,
    },
    /// The Claude accounts, each checked, and `project`'s account.
    #[serde(rename = "agents.accounts")]
    Accounts {
        #[serde(default)]
        project: Option<ProjectId>,
    },
    /// Adds an account (an empty `id`) or changes one, then answers
    /// `agents.accounts`. The default account keeps its folder.
    #[serde(rename = "agents.save_account")]
    SaveAccount { account: Account },
    /// Removes an account; projects that used it go back to the default
    /// one. Answers `agents.accounts`.
    #[serde(rename = "agents.remove_account")]
    RemoveAccount { id: String },
    /// Signs account `account` in for sandboxed agents
    /// (`docs/specs/sandbox-sign-in.md`): runs the agent's own sign-in in
    /// the sandbox's sign-in profile, which opens the browser, and waits
    /// for it to end. Ovra never sees the exchange. Only the person starts
    /// it. Answers `agents.accounts`, each account checked again.
    #[serde(rename = "agents.sign_in")]
    SignIn { account: String },
    /// Sets the account every project's sessions start with unless the
    /// project has its own; `"default"` keeps the built-in account as the
    /// person's choice, `null` clears the choice (the first account picked
    /// for a project then becomes it). Answers `ok`.
    #[serde(rename = "agents.set_default_account")]
    SetDefaultAccount { account: Option<String> },
    /// Sets (or with `null` clears) the account `project`'s sessions start
    /// with when none is chosen, over the default account. While the person
    /// has chosen no default, the account most projects picked becomes it,
    /// and projects that picked none keep the built-in one. Answers `ok`.
    #[serde(rename = "agents.set_project_account")]
    SetProjectAccount {
        project: ProjectId,
        account: Option<String>,
    },
    /// What trusting the project would load.
    #[serde(rename = "agents.project_config")]
    ProjectConfig { project: ProjectId },
    /// Sessions of a project, oldest first.
    #[serde(rename = "agents.list")]
    List { project: ProjectId },
    /// Sessions of every project, or of `project`, whose title, project
    /// name or conversation has every word of `query`; newest activity
    /// first, at most [`HISTORY_LIMIT`].
    #[serde(rename = "agents.history")]
    History {
        #[serde(default)]
        query: String,
        #[serde(default)]
        project: Option<ProjectId>,
    },
    /// Starts a session with a first prompt.
    #[serde(rename = "agents.start")]
    Start {
        project: ProjectId,
        agent: AgentKind,
        mode: SessionMode,
        prompt: String,
        /// The Claude account; `None` uses the project's.
        #[serde(default)]
        account: Option<String>,
        /// What the person added with `@`; it follows the prompt as Ovra's.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        context: Vec<ContextItem>,
        /// Research only: no web (`WebSearch`, `WebFetch`), for prompts
        /// that carry other people's text (ADR 0013). An `Issue` or `Check`
        /// context item sets it by itself.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        no_web: bool,
        /// Claude only: the model to ask for; `None` runs the account's
        /// default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<AgentModel>,
        /// Claude only: its effort and context, and Settings' ceiling
        /// (`docs/specs/model-effort.md`).
        #[serde(default, skip_serializing_if = "TaskLevels::is_default")]
        levels: TaskLevels,
        /// Direct only: the agent proposes a plan first and changes no
        /// file until the person approves it (`docs/specs/plan-first.md`).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        plan_first: bool,
        /// Research only: an open review item of the project, whose own
        /// folder the session reads instead of the main checkout
        /// (`docs/specs/second-opinion.md`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        review: Option<ReviewId>,
        /// The task's access level (`SessionInfo::access`); `None` takes
        /// the project's level for new tasks as the session starts, and a
        /// later change there never reaches it. `bad_request` for a
        /// level above this machine's cap.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        access: Option<AccessLevel>,
    },
    /// Sets the access level of `session`'s task: its coordinator and every
    /// part, or the session alone outside a task (ADR 0019). Only the
    /// person, on the computer. A waiting request stays waiting unless
    /// `run_waiting` names it: those are then allowed once, as the person.
    /// `bad_request` for a level above this machine's cap and for an id that is not a waiting
    /// request of the task, and then nothing changes. Answers `ok`.
    #[serde(rename = "agents.set_access")]
    SetAccess {
        session: SessionId,
        level: AccessLevel,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        run_waiting: Vec<super::permissions::PermissionId>,
    },
    /// Lets `session`'s task (its coordinator and every part, or the
    /// session alone outside a task) read `path`, or also write it with
    /// `write`, from its next command on (`SessionInfo::grants`). Only the
    /// person, on the computer. `bad_request` for a path that is not
    /// absolute, holds `..`, is the whole disk, holds or is in Ovra's data,
    /// or names a key or password folder. Answers `ok`.
    #[serde(rename = "agents.grant")]
    Grant {
        session: SessionId,
        path: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        write: bool,
    },
    /// Takes `path` back from `session`'s task, from its next command on.
    /// Answers `ok`, also when the task did not have it.
    #[serde(rename = "agents.revoke")]
    Revoke { session: SessionId, path: String },
    /// Adds `item` of an agreement the person accepted to `session`'s task
    /// (its coordinator and every part, or the session alone outside a
    /// task): from now on it runs without asking (`SessionInfo::agreed`).
    /// Only the person: on the computer, or on a paired phone what an
    /// open question on the task's board asks for (ADR 0014). Answers `ok`.
    #[serde(rename = "agents.agree")]
    Agree { session: SessionId, item: Agreed },
    /// Sets the model, effort and context of `session`'s task: its
    /// coordinator and every part, or the session alone outside a task;
    /// the person's pick, which the coordinator no longer changes. A
    /// running session takes it from its next message. Claude only: a
    /// task's other sessions keep theirs. Answers `ok`.
    #[serde(rename = "agents.set_level")]
    SetLevel { session: SessionId, level: Level },
    /// Sends the next message. Answers `ok`.
    #[serde(rename = "agents.send")]
    Send {
        session: SessionId,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        context: Vec<ContextItem>,
    },
    /// Sends the next message once the running turn ends, or now if none
    /// runs; also for a session that waits to start. Refused (`conflict`)
    /// when [`MAX_QUEUED`] wait already. Answers `ok`; `agents.queue`
    /// tells the new queue.
    #[serde(rename = "agents.queue")]
    Queue {
        session: SessionId,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        context: Vec<ContextItem>,
    },
    /// A side question about a running session's task
    /// (`docs/specs/side-questions.md`): the agent answers from its
    /// conversation so far, without tools, in a branch the session never
    /// sees, while its turn goes on. Not kept. Refused (`conflict`) once the
    /// session has ended or while it answers another one; `unavailable` for
    /// a provider that cannot branch a conversation. Answers `agents.aside`.
    #[serde(rename = "agents.aside")]
    Aside {
        session: SessionId,
        question: String,
    },
    /// New text for lines `from_line` to `to_line` (1-based, whole lines)
    /// of `path`, as `ask` says (`docs/specs/inline-edit.md`): the agent
    /// answers once, without tools, from the lines and those around them;
    /// it never writes the file. `text` is the file as the editor shows
    /// it. Answers `agents.edited`, or `agents.edit_needs_include` when the
    /// file looks secret and `confirmed` is not set; `unavailable` where
    /// Claude runs in a terminal.
    #[serde(rename = "agents.edit")]
    Edit {
        project: ProjectId,
        path: String,
        text: String,
        from_line: u32,
        to_line: u32,
        ask: String,
        /// The person chose Send anyway.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        confirmed: bool,
    },
    /// Takes a queued message back; `not_found` once it was sent. Answers
    /// `ok`.
    #[serde(rename = "agents.unqueue")]
    Unqueue { session: SessionId, id: u32 },
    /// Ovra no longer continues the session by itself when its plan's limit
    /// resets (`SessionInfo::plan_wait_ms`). Answers `ok`, also when
    /// nothing waited.
    #[serde(rename = "agents.cancel_plan_wait")]
    CancelPlanWait { session: SessionId },
    /// What fills the context of a running session now, by part. Asks the
    /// agent; `unavailable` where it cannot say, `conflict` once the
    /// session has ended. Answers `agents.context`.
    #[serde(rename = "agents.context")]
    Context { session: SessionId },
    /// The end of what a background command of a running session wrote
    /// (`SessionInfo::background`). Asks the agent; `unavailable` where it
    /// cannot say, `conflict` once the session has ended. Answers
    /// `agents.background_output`.
    #[serde(rename = "agents.background_output")]
    BackgroundOutput { session: SessionId, job: String },
    /// Stops one background command or subagent of a running session; the
    /// session goes on. Answers `ok`; `agents.background` follows.
    #[serde(rename = "agents.stop_background")]
    StopBackground { session: SessionId, job: String },
    /// The usage windows of the plan that pays for `session`, else for
    /// `account` ([`Account::id`], [`DEFAULT_ACCOUNT`] for the built-in
    /// one): each account has its own plan, so one of the two is needed
    /// (`bad_request`). Asks a running session of that account, which
    /// asks the plan; empty when the plan has no windows (an API key).
    /// `unavailable` when no running session can say. Answers
    /// `agents.plan_usage`.
    #[serde(rename = "agents.plan_usage")]
    PlanUsage {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<SessionId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    /// The person approves the plan of a session in plan first: Ovra lets
    /// it change files again and tells it to go ahead. Refused (`conflict`)
    /// while a turn runs. Answers `ok`.
    #[serde(rename = "agents.approve_plan")]
    ApprovePlan { session: SessionId },
    /// Gives the task a new name: the first line of `title`, at most 80
    /// characters, kept across restarts. Refused (`bad_request`) when that
    /// line is blank. Answers `ok`; clients hear `agents.renamed`.
    #[serde(rename = "agents.rename")]
    Rename { session: SessionId, title: String },
    /// Sets what kind of work the task is (`SessionInfo::kind`), one word
    /// of `TASK_KINDS`; Ovra no longer picks it. Refused (`bad_request`)
    /// for any other word. Answers `ok`; clients hear `agents.kind`.
    #[serde(rename = "agents.set_kind")]
    SetKind { session: SessionId, kind: String },
    /// Goes on with tasks the person stopped (the Undo of "Stop all"), each
    /// at its own level, a lead with its parts, as the Coordinator's
    /// `RESUME` does. Answers `agents.resumed`.
    #[serde(rename = "agents.go_on")]
    GoOn { sessions: Vec<SessionId> },
    /// Continues an ended session, also one from before a restart, with a
    /// new prompt. Answers `agents.session`.
    #[serde(rename = "agents.resume")]
    Resume { session: SessionId, prompt: String },
    /// The project's conversations with Claude that Ovra did not start (the
    /// person's own, in a terminal, in the main checkout), newest first, at
    /// most [`TERMINAL_CONVERSATIONS_LIMIT`]; those Ovra took in are left
    /// out. Answers `agents.from_terminal`.
    #[serde(rename = "agents.from_terminal")]
    FromTerminal { project: ProjectId },
    /// Takes the conversation `id`, one `agents.from_terminal` lists, into
    /// Ovra: a stopped task in the main checkout whose next message
    /// (`agents.resume`) continues it. `not_found` for any other id.
    /// Answers `agents.session`.
    #[serde(rename = "agents.take_from_terminal")]
    TakeFromTerminal { project: ProjectId, id: String },
    /// Opens a terminal in the session's folder that runs the agent's own
    /// command to continue its conversation there. Refused (`conflict`)
    /// while the session runs or before the agent named its conversation.
    /// Answers `agents.in_terminal`; the terminal is then like any other.
    #[serde(rename = "agents.continue_in_terminal")]
    ContinueInTerminal {
        session: SessionId,
        size: super::terminals::TermSize,
    },
    /// Continues the sessions that Ovra's quit cut off
    /// ([`SessionInfo::interrupted`]): `session`, or all of `project`'s,
    /// coordinators first, with Ovra's note that it was cut off. Answers
    /// `agents.resumed`.
    #[serde(rename = "agents.resume_interrupted")]
    ResumeInterrupted {
        project: ProjectId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<SessionId>,
    },
    /// The person reacts with `emoji` to the agent's message `seq` (as
    /// `agents.message` numbers it), or takes that reaction back (`on`
    /// false): an [`AgentMessage::Reacted`] joins the transcript, and the
    /// agent hears of it (`docs/specs/reactions.md`). Only the agent's own
    /// text takes one. Answers `ok`, also when nothing changes.
    #[serde(rename = "agents.react")]
    React {
        session: SessionId,
        seq: u64,
        emoji: String,
        on: bool,
    },
    /// The person changes the words of their own message `seq` (as
    /// `agents.message` numbers it) to `text`: an [`AgentMessage::Edited`]
    /// joins the transcript and the agent gets a note about it
    /// (`docs/specs/edit-message.md`). The same words change nothing.
    /// Answers `ok`.
    #[serde(rename = "agents.edit_sent")]
    EditSent {
        session: SessionId,
        seq: u64,
        text: String,
    },
    /// The sessions whose text this client shows as it is written: from now
    /// on it hears all their `agents.text_delta`, of the others only the
    /// first of each message. Replaces what it watched before. Answers
    /// `agents.watch_text` with what each has written so far.
    #[serde(rename = "agents.watch_text")]
    WatchText { sessions: Vec<SessionId> },
    /// Ends the current turn; the session then waits for the next message.
    /// Pending permission requests are denied. Answers `ok`.
    #[serde(rename = "agents.interrupt")]
    Interrupt { session: SessionId },
    /// Stops the session. Answers `ok`.
    #[serde(rename = "agents.stop")]
    Stop { session: SessionId },
    /// Every message of the session so far.
    #[serde(rename = "agents.transcript")]
    Transcript { session: SessionId },
    /// How many of the project's agents work, of how many may.
    #[serde(rename = "agents.capacity")]
    Capacity { project: ProjectId },
    /// How many agents may work at once in each project.
    #[serde(rename = "agents.limit")]
    Limit,
    /// Sets how many agents may work at once in each project; refused
    /// (`bad_request`) outside [`AgentLimit`]'s range. Queued workers start
    /// if it rose. Answers `agents.limit` and sends `agents.limit_changed`.
    #[serde(rename = "agents.set_limit")]
    SetLimit { limit: u32 },
    /// How many research sessions may work at once in each project
    /// (ADR 0013), apart from the agents of `agents.limit`.
    #[serde(rename = "agents.research_limit")]
    ResearchLimit,
    /// Sets it; refused (`bad_request`) outside [`AgentLimit`]'s range.
    /// Answers `agents.research_limit` and sends
    /// `agents.research_limit_changed`.
    #[serde(rename = "agents.set_research_limit")]
    SetResearchLimit { limit: u32 },
    /// Whether Claude sessions start in a terminal
    /// (`docs/specs/claude-terminal-fallback.md`).
    #[serde(rename = "agents.terminal")]
    Terminal,
    /// Turns it on or off for sessions started from now on. Answers
    /// `agents.terminal` and sends `agents.terminal_changed`.
    #[serde(rename = "agents.set_terminal")]
    SetTerminal { on: bool },
    /// The switches of [`PersonEnvSwitches`]. Answers `agents.person_env`.
    #[serde(rename = "agents.person_env")]
    PersonEnv,
    /// Sets both, for sessions started from now on. Answers
    /// `agents.person_env`.
    #[serde(rename = "agents.set_person_env")]
    SetPersonEnv(PersonEnvSwitches),
    /// The switches of [`AccessSwitches`]. Answers `agents.access_switches`.
    #[serde(rename = "agents.access_switches")]
    AccessSwitches,
    /// Sets the switches it names, keeping the others, so two windows
    /// never undo each other's change. A task above the level they now
    /// allow comes down to it. Answers `agents.access_switches`.
    #[serde(rename = "agents.set_access_switches")]
    SetAccessSwitches(AccessSwitchesChange),
    /// The kept tail of a terminal session's screen, and the `seq` of the
    /// last `agents.screen` event in it.
    #[serde(rename = "agents.screen")]
    Screen { session: SessionId },
    /// Keys the person typed into a terminal session's screen; refused
    /// (`unavailable`) for a session without one.
    #[serde(rename = "agents.screen_input")]
    ScreenInput { session: SessionId, data: String },
    /// The size the person's view of the screen has now.
    #[serde(rename = "agents.screen_resize")]
    ScreenResize {
        session: SessionId,
        size: super::terminals::TermSize,
    },
    /// The turns of a direct session that can be gone back to, newest first.
    #[serde(rename = "agents.checkpoints")]
    Checkpoints { session: SessionId },
    /// Sets the agent's changes since before `turn` back; files changed
    /// outside the agent since stay and are listed as conflicts. Refused
    /// (`conflict`) while a turn runs, `not_found` for a dropped turn.
    /// Answers `agents.went_back`.
    #[serde(rename = "agents.go_back")]
    GoBack { session: SessionId, turn: u32 },
    /// Puts back what the last go-back restored, until the next turn
    /// starts. Answers `agents.undid_go_back`.
    #[serde(rename = "agents.undo_go_back")]
    UndoGoBack { session: SessionId },
}

/// A session `agents.resume_interrupted` could not continue.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotResumed {
    pub session: SessionId,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum AgentsResponse {
    #[serde(rename = "agents.providers")]
    Providers(Vec<ProviderInfo>),
    #[serde(rename = "agents.watch_text")]
    WatchText(Vec<WrittenSoFar>),
    #[serde(rename = "agents.setup")]
    Setup(AgentSetup),
    #[serde(rename = "agents.accounts")]
    Accounts(AccountsOverview),
    #[serde(rename = "agents.project_config")]
    ProjectConfig(ProjectConfigReview),
    #[serde(rename = "agents.list")]
    List(Vec<SessionInfo>),
    #[serde(rename = "agents.history")]
    History(Vec<HistoryEntry>),
    /// Boxed: a session is far larger than the other answers.
    #[serde(rename = "agents.session")]
    Session(Box<SessionInfo>),
    #[serde(rename = "agents.from_terminal")]
    FromTerminal(Vec<TerminalConversation>),
    /// The terminal `agents.continue_in_terminal` opened.
    #[serde(rename = "agents.in_terminal")]
    InTerminal {
        terminal: super::terminals::TerminalId,
    },
    #[serde(rename = "agents.transcript")]
    Transcript(SessionTranscript),
    #[serde(rename = "agents.capacity")]
    Capacity(AgentCapacity),
    #[serde(rename = "agents.limit")]
    Limit(AgentLimit),
    #[serde(rename = "agents.research_limit")]
    ResearchLimit(AgentLimit),
    #[serde(rename = "agents.terminal")]
    Terminal { on: bool },
    #[serde(rename = "agents.person_env")]
    PersonEnv(PersonEnvSwitches),
    #[serde(rename = "agents.access_switches")]
    AccessSwitches(AccessSwitches),
    #[serde(rename = "agents.screen")]
    Screen { data: String, seq: u64 },
    #[serde(rename = "agents.checkpoints")]
    Checkpoints(Vec<Checkpoint>),
    #[serde(rename = "agents.resumed")]
    Resumed {
        resumed: Vec<SessionId>,
        /// The ones that could not continue, each with why.
        left: Vec<NotResumed>,
    },
    #[serde(rename = "agents.went_back")]
    WentBack {
        /// Files set back, relative to the work dir.
        restored: Vec<String>,
        /// Files left as they are: changed outside the agent since.
        conflicts: Vec<String>,
        /// `agents.undo_go_back` can undo it.
        can_undo: bool,
    },
    /// The new text of the lines `agents.edit` named.
    #[serde(rename = "agents.edited")]
    Edited { text: String },
    /// `agents.edit` sent nothing: the file needs the person's Send anyway.
    #[serde(rename = "agents.edit_needs_include")]
    EditNeedsInclude { warning: ContextWarning },
    /// The answer to `agents.aside`, as the agent wrote it (Markdown).
    #[serde(rename = "agents.aside")]
    Aside { answer: String },
    #[serde(rename = "agents.context")]
    Context(ContextBreakdown),
    #[serde(rename = "agents.background_output")]
    BackgroundOutput(BackgroundOutput),
    #[serde(rename = "agents.plan_usage")]
    PlanUsage { windows: Vec<PlanWindow> },
    #[serde(rename = "agents.undid_go_back")]
    UndidGoBack {
        /// Files put back as they were before the go-back.
        restored: Vec<String>,
        /// Files left as they are: changed since the go-back.
        conflicts: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum AgentsEvent {
    /// The person changed how many agents may work at once; clients ask
    /// for capacities again.
    #[serde(rename = "agents.limit_changed")]
    LimitChanged(AgentLimit),
    /// The same for research sessions (`agents.research_limit`).
    #[serde(rename = "agents.research_limit_changed")]
    ResearchLimitChanged(AgentLimit),
    /// The person turned the terminal start on or off; clients ask for
    /// providers again.
    #[serde(rename = "agents.terminal_changed")]
    TerminalChanged { on: bool },
    /// What a terminal session drew next: raw terminal output. `seq`
    /// numbers it from 1; one at most the `agents.screen` answer's is not
    /// new.
    #[serde(rename = "agents.screen")]
    Screen {
        session: SessionId,
        data: String,
        seq: u64,
    },
    #[serde(rename = "agents.message")]
    Message {
        session: SessionId,
        message: AgentMessage,
        /// The message's number in the session, from 1, counting every
        /// message ever added: one a client already has from
        /// `agents.transcript` (`seq` at most the transcript's) is not new.
        seq: u64,
    },
    /// A session started or changed state.
    #[serde(rename = "agents.status")]
    Status {
        session: SessionId,
        project: ProjectId,
        status: AgentStatus,
        /// `SessionInfo::status_since_ms`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        since_ms: Option<u64>,
        /// `SessionInfo::activity` in the new state.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        activity: Option<Box<Activity>>,
        /// `SessionInfo::access`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        access: Option<AccessLevel>,
    },
    /// What the session left running in the background changed
    /// (`SessionInfo::background`).
    #[serde(rename = "agents.background")]
    Background {
        session: SessionId,
        jobs: Vec<BackgroundJob>,
    },
    /// What a working session is doing changed while its status stayed
    /// (`SessionInfo::activity`; `None`: between tool calls).
    #[serde(rename = "agents.activity")]
    Activity {
        session: SessionId,
        activity: Option<Box<Activity>>,
    },
    /// The agent said who pays for the session (`SessionInfo::billing`).
    #[serde(rename = "agents.billing")]
    Billing {
        session: SessionId,
        billing: Billing,
    },
    /// The runtime said how it runs the session's process
    /// (`SessionInfo::sandbox`; `None`: without a sandbox).
    #[serde(rename = "agents.sandbox")]
    Sandbox {
        session: SessionId,
        sandbox: Option<SandboxReport>,
    },
    /// The next piece of the assistant text the agent is writing now, for
    /// display only: the complete `AssistantText` message replaces what
    /// came so far, and the transcript never keeps these.
    /// `seq` counts the session's pieces: a piece at or below the `seq` of
    /// what `agents.watch_text` answered is in that text already. A client
    /// that asked hears every piece of the sessions it watches, and of the
    /// others only the first of each message (`start`): that one says the
    /// agent is writing.
    #[serde(rename = "agents.text_delta")]
    TextDelta {
        session: SessionId,
        text: String,
        seq: u64,
        /// The first piece of a message. Not sent: it decides who hears it.
        #[serde(skip)]
        start: bool,
    },
    /// The session's queue changed (`SessionInfo::queue`).
    #[serde(rename = "agents.queue")]
    Queue {
        session: SessionId,
        queue: Vec<QueuedMessage>,
    },
    /// The session entered or left plan first (`SessionInfo::planning`).
    #[serde(rename = "agents.planning")]
    Planning { session: SessionId, planning: bool },
    /// The session's model, effort or context, or who set them, changed
    /// (`agents.set_level`).
    #[serde(rename = "agents.level")]
    Level {
        session: SessionId,
        level: Level,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pick: Option<LevelPick>,
    },
    /// The person renamed the task (`SessionInfo::title`).
    #[serde(rename = "agents.renamed")]
    Renamed { session: SessionId, title: String },
    /// The task's kind changed (`SessionInfo::kind`).
    #[serde(rename = "agents.kind")]
    Kind { session: SessionId, kind: String },
    /// Ovra will continue the session by itself at `until_ms`, or no longer
    /// will (`None`): `SessionInfo::plan_wait_ms`.
    #[serde(rename = "agents.plan_wait")]
    PlanWait {
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        until_ms: Option<u64>,
        /// `SessionInfo::wait_retry`.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        retry: bool,
    },
    /// A working session may be stuck, or no longer looks so (`None`).
    #[serde(rename = "agents.stuck")]
    Stuck {
        session: SessionId,
        stuck: Option<Stuck>,
    },
}

/// A simulator a project's agents started or made, kept to reuse.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PooledSim {
    pub device: super::simulator::DeviceId,
    pub project: ProjectId,
    /// When an agent last used it (milliseconds since the epoch).
    pub used_ms: u64,
    /// An agent made it (`simctl create`): only such a one is cleaned
    /// without asking. One it only started may be the person's own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub made: bool,
}
