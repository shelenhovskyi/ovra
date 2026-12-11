import type { ContextItem, ContextWarning } from "./context";
import type { AgentContext, AgentEffort, Level, LevelPick, TaskLevels } from "./levels";
import type { PermissionId } from "./permissions";
import type { AccessLevel } from "./policy";
import type { ProjectId } from "./projects";
import type { ReviewId } from "./review";
import type { TerminalId, TermSize } from "./terminals";

export type SessionId = string;

/**
 * A provider (ADR 0011). `claude`: the user's installed Claude Code (ADR 0006);
 * `gemini`: Gemini CLI and `codex`: Codex (through `codex-acp`), both over ACP.
 */
/** `claude_cloud`: a Claude cloud session started with `claude --cloud`, for template parts only (ADR 0035). */
export type AgentKind = "claude" | "gemini" | "codex" | "claude_cloud";

/** A provider the runtime can start sessions of (`agents.providers`). */
export type ProviderInfo = {
  id: AgentKind;
  /** What the UI calls it, such as `Claude`. */
  name: string;
  capabilities: Capabilities;
  /** What its sessions can do when they start in a terminal (`agents.set_terminal`); absent: no terminal start. */
  terminal?: Capabilities;
};

/** What a provider's sessions can do; leave out what one cannot. */
export type Capabilities = {
  /** Asks before each tool call that needs approval. */
  approvals: boolean;
  /** Ovra's policies hold even in modes that skip approvals; without it the agent alone decides when to ask. */
  enforced_policy: boolean;
  /** Reaches Ovra's IDE tools (coordinator, workers, servers, browser). */
  ide_tools: boolean;
  /** Can run as a read-only coordinator. */
  read_only_role: boolean;
  resume: boolean;
  fork: boolean;
  interrupt: boolean;
  /** Streams the text it is writing (`agents.text_delta`). */
  text_deltas: boolean;
  subagents: boolean;
  usage: boolean;
  cost: boolean;
  /** Says who pays (`agents.billing`). */
  billing: boolean;
  /** Runs accounts with configuration folders of their own. */
  accounts: boolean;
  /** Sees images sent with a message (pasted screenshots). */
  images: boolean;
  /** Without `enforced_policy`, still works in the project's folder once the project's `AgentsInFolder` rule lets it. */
  folder_when_allowed?: boolean;
};

/** ADR 0005: `direct` works in the main checkout, `isolated` in a worktree (phase 3). */
/** `research` reads the main checkout and searches the web, changes nothing; own cap (ADR 0013). */
export type SessionMode = "direct" | "isolated" | "research";

/** The Claude model a session asks for (`claude --model`); closed set. */
export type AgentModel = "opus" | "sonnet" | "haiku" | "fable";

/** Closed set: the UI shows exactly these states. */
export type AgentStatus =
  /** The project has as many agents working as it may; it starts when one finishes. */
  | { state: "queued" }
  /** A worker's worktree is prepared (`.worktreeinclude`, `.ovra/worktree.json`); counts as working. `Worker.setup` has the step. */
  | { state: "preparing" }
  | { state: "starting" }
  | { state: "working" }
  | { state: "waiting_for_approval" }
  | { state: "idle" }
  | { state: "stopped" }
  | { state: "failed"; message: string };

/** How many agents of a project work at once, of how many it may run. */
export type AgentCapacity = {
  /** Direct sessions and workers that have not ended; not coordinators, nor workers idle after asking for review. */
  working: number;
  limit: number;
  /** Sessions waiting for a free place, and workers still being set up to wait. */
  queued: number;
  /** Research sessions that work now, counted apart from `working`. */
  research_working: number;
  research_limit: number;
  /** The waiting sessions, in the order they start. */
  waiting: SessionId[];
};

/** The kinds of work a task can be (core: `TASK_KINDS`), in its order; "other" fits anything else. */
export type TaskKind =
  | "other"
  | "feature"
  | "improve"
  | "bug"
  | "refactor"
  | "cleanup"
  | "remove"
  | "upgrade"
  | "migration"
  | "deps"
  | "research"
  | "question"
  | "plan"
  | "idea"
  | "review"
  | "tests"
  | "docs"
  | "writing"
  | "release"
  | "deploy"
  | "build"
  | "ci"
  | "git"
  | "merge"
  | "settings"
  | "config"
  | "scripts"
  | "code"
  | "types"
  | "speed"
  | "memory"
  | "monitoring"
  | "logs"
  | "security"
  | "auth"
  | "ui"
  | "dashboard"
  | "design"
  | "styles"
  | "text"
  | "images"
  | "accessibility"
  | "translation"
  | "mobile"
  | "desktop"
  | "database"
  | "data"
  | "api"
  | "network"
  | "email"
  | "notifications"
  | "users"
  | "payments"
  | "chat"
  | "schedule"
  | "calendar"
  | "files"
  | "backup"
  | "containers"
  | "ai"
  | "maps"
  | "shop"
  | "game"
  | "math"
  | "other";

export type SessionInfo = {
  id: SessionId;
  project: ProjectId;
  agent: AgentKind;
  mode: SessionMode;
  status: AgentStatus;
  /** The first line of the first prompt, until the person or the agent names it (`named`). */
  title: string;
  /** The person named it (`agents.rename`) or the agent did after its first turn; absent when false. */
  named?: boolean;
  /** What kind of work it is, one of `TaskKind`, for its icon in the list; absent until the naming agent says. */
  kind?: TaskKind;
  /** The person chose `kind` (`agents.set_kind`); absent when false. */
  kind_chosen?: boolean;
  /** The sum of every finished turn's usage. */
  usage: TurnUsage;
  /** Whether `agents.resume` can continue it: it ended and the agent reported its own id. */
  resumable: boolean;
  /** Who pays for the session's usage, as the agent said when it started. */
  billing: Billing | null;
  /** The sandbox the runtime ran it in; null while unknown or without one (`sandbox_reported` tells them apart). */
  sandbox: SandboxReport | null;
  /** Whether the runtime reported how it runs the current process: false while it starts. Sessions saved before the field read as false; a set `sandbox` counts as reported. */
  sandbox_reported: boolean;
  /** The Claude account it runs with (`Account.id`); null for the default account. */
  account: string | null;
  /** Files were set back to before this turn (from 1): it and later turns show as undone (absent from older cores). */
  undone_from?: number | null;
  /** `agents.undo_go_back` can put back what the last go-back restored (absent from older cores). */
  can_undo_go_back?: boolean;
  /** A research session started without WebSearch. */
  no_web?: boolean;
  /** The model it asked for; absent for the account's default. */
  model?: AgentModel;
  /** The effort it asked for; absent for the account's default. */
  effort?: AgentEffort;
  /** Absent for `auto`. */
  context_size?: AgentContext;
  /** Who set `model`, `effort` and `context_size`, and why; absent when nothing was picked. */
  pick?: LevelPick;
  /** When it started, ms since the Unix epoch; null for sessions saved before it was kept (absent from older cores). */
  started_ms?: number | null;
  /** Its latest message or change of status, ms since the Unix epoch; null for sessions saved before it was kept. */
  active_ms?: number | null;
  /** Since when it has its `status`, ms since the Unix epoch; absent for sessions saved before it was kept. */
  status_since_ms?: number;
  /** Plan first: Ovra refuses its file changes until the person approves its plan (`agents.approve_plan`). */
  planning?: boolean;
  /** What the person queued while a turn ran, oldest first; absent when empty. */
  queue?: QueuedMessage[];
  /** It was working when Ovra last quit or crashed and has not run since: `agents.resume_interrupted` continues it (absent when false). */
  interrupted?: boolean;
  /** The person stopped its last turn before it finished (an `interrupted` message); a new message clears it (absent when false). */
  turn_stopped?: boolean;
  /** Its turn had finished when Ovra last quit: Stopped only because Ovra closed (absent when false). */
  idle_at_quit?: boolean;
  /** It runs in a terminal: the agent asks there, not through Ovra. */
  terminal?: boolean;
  /** Why it may be stuck while it works; absent when it looks fine (`agents.stuck` sends changes). */
  stuck?: Stuck | null;
  /**
   * When Ovra continues it by itself, in ms since the Unix epoch: its last turn hit the plan's
   * usage limit, which resets then. Absent when nothing waits (`agents.plan_wait` sends changes).
   */
  plan_wait_ms?: number | null;
  /** `plan_wait_ms` waits for a passing failure of the service (busy, timed out), not the plan: Ovra tries the turn again then. */
  wait_retry?: boolean;
  /** The name of the schedule that started it (ADR 0017); absent for a person's start. */
  schedule?: string;
  /**
   * What it is doing now, while it works: the latest tool call of its turn that has no result yet.
   * Absent between calls, once the turn ended and for a session that does not work
   * (`agents.activity` sends changes, `agents.status` carries it).
   */
  activity?: Activity;
  /**
   * Its task's access level, which decides its calls: as started (a coordinator's workers get their
   * coordinator's) or set since (`agents.set_access`). Absent only for a session started before levels: the project's, as it is at each call.
   */
  access?: AccessLevel;
  /**
   * What the agent left running in the background (a command started with `run_in_background`, a
   * background subagent), oldest first. While any runs the task is not done: the agent goes on by
   * itself once each ends. Absent when nothing runs (`agents.background` sends changes).
   */
  background?: BackgroundJob[];
  /** What the person let its task use beyond the task's boundary (`agents.grant`). */
  grants?: BoundaryGrant[];
  /** What else the person agreed its task does without asking, in an accepted agreement (`agents.agree`). */
  agreed?: Agreed[];
};

/** An item of an accepted agreement that is not a folder or a site. */
export type Agreed = { key: "ovra_tool"; name: AgreedTool } | { key: "push_branch" };

/** Ovra's tools that ask the person first, which an agreement may let run unasked. */
export type AgreedTool = "simulator_install" | "simulator_launch";

/** A folder or file the person let a task read, or also write, beyond its boundary. */
export interface BoundaryGrant {
  /** Absolute. */
  path: string;
  write?: boolean;
}

/** One piece of work a session left running in the background (`SessionInfo.background`). */
export interface BackgroundJob {
  /** The agent's own id for it. */
  id: string;
  /** What it runs, in the agent's words. */
  description: string;
  /**
   * `command` and `watch`: `agents.background_output` reads its output. A `watch` (the agent's
   * Monitor) only waits to wake the agent: it does no work, so the session is not busy for it.
   */
  kind: "command" | "agent" | "watch";
  /** When Ovra first saw it, in ms since the Unix epoch. */
  started_ms: number;
}

/** The end of a background command's output (`agents.background_output`). */
export interface BackgroundOutput {
  /** The last few KiB the command wrote, as plain text. */
  output: string;
  /** `output` is only the end of a longer output. */
  truncated: boolean;
}

/** The tool call a session is on now: enough for one line such as "Editing src/a.rs", without the call's input. */
export type Activity = {
  /** The agent's own tool name. */
  name: string;
  call: ToolCall;
};

/** A message that waits for the running turn to end (`agents.queue`). */
export interface QueuedMessage {
  id: number;
  /** The person's text, without its `@` context. */
  text: string;
}

/** The most messages that wait in one session's queue. */
export const MAX_QUEUED = 10;

/** Why a working session may be stuck: a hint only, Ovra never stops it for this. */
export type Stuck =
  /** The same tool call got the same result `times` times this turn. */
  | { kind: "repeating"; name: string; call: ToolCall; times: number }
  /** The last `times` tool calls all failed. */
  | { kind: "failing"; times: number }
  /** Nothing came from the agent for `minutes` minutes while it worked. */
  | { kind: "silent"; minutes: number }
  /** `steps` tool calls that repeat an earlier call, and `tokens` tokens of finished turns that made no new call, since a session whose work is to change files last changed one. */
  | { kind: "spinning"; steps: number; tokens: number };

/** A session `agents.resume_interrupted` could not continue, and why. */
export type NotResumed = { session: SessionId; reason: string };

/** A piece of a message with the first matched word at `from`..`to` (UTF-16 offsets). */
export type Snippet = { text: string; from: number; to: number };

/** A session `agents.history` found; `snippet` is null when the title or project name matched, or nothing was searched for. */
export type HistoryEntry = { session: SessionInfo; snippet: Snippet | null };

/** A conversation of the person's own with the agent in the main checkout, not started by Ovra (`docs/specs/terminal-sessions.md`); at most 20 come. */
export type TerminalConversation = { id: string; title: string; active_ms: number };

/** A direct session's turn whose files can be set back to before it. */
export type Checkpoint = {
  /** From 1. */
  turn: number;
  /** When its message was sent, ms since the Unix epoch. */
  at_ms: number;
  /** The first line of its message. */
  message: string;
  files_changed: number;
};

/** How the runtime actually ran a session. */
export type SandboxReport = {
  name: string;
  network: "blocked" | "proxy" | "open";
  /** What the sandbox does not cover, each a short phrase such as "DNS lookups"; empty when none are known. */
  gaps: string[];
};

export type TurnUsage = {
  input_tokens: number;
  output_tokens: number;
  /** Millionths of a US dollar, if the agent reports a cost. */
  cost_micro_usd: number | null;
  /** How much of its context the conversation fills after the turn, and how much the model holds; a sum keeps the latest. */
  context_tokens?: number;
  context_window?: number;
  /** Tokens its subagents read and wrote, on top of the two above; left out when none. */
  helper_tokens?: number;
  /** How long it ran, in ms; left out when unknown. */
  busy_ms?: number;
};

/** What fills a running session's context now, by part, as the agent counts it (`agents.context`). */
export type ContextBreakdown = {
  used: number;
  window: number;
  /** In the agent's order and words: the parts that fill it, then the room kept for compacting and the free room. */
  parts: ContextPart[];
};

export type ContextPart = { name: string; tokens: number; kind: "used" | "buffer" | "free" };

/** One usage window of the person's plan (`agents.plan_usage`). */
export type PlanWindow = {
  /** "5 hours", "Week", "Week, Opus" or a model's own weekly window. */
  name: string;
  /** Share used, 0 to 100. */
  used_percent: number;
  /** When it resets, ms since the Unix epoch, if the plan says. */
  resets_at_ms?: number;
};

/** Who wrote a message an agent was sent: the person, the task's coordinator, Ovra in its own words, or `unknown` for one saved before Ovra recorded it. */
export type MessageFrom = "person" | "coordinator" | "ovra" | "unknown";

/** A tool call's kind: ACP's list plus `subagent`; unknown kinds arrive as `other`. */
export type ToolKind =
  | "read"
  | "edit"
  | "delete"
  | "move"
  | "search"
  | "execute"
  | "think"
  | "fetch"
  | "subagent"
  | "other";

/** What a tool call does, in terms every agent shares; the runtime maps its own tools to these. */
export type ToolCall = {
  kind: ToolKind;
  /** The files it reads or changes, as the agent wrote them. */
  paths?: string[];
  /** The shell command of an `execute` call. */
  command?: string;
  /** The URL of a `fetch` call. */
  url?: string;
};

/**
 * A session's transcript (`agents.transcript`). Replies and events travel
 * apart, so a message can come here and again as an `agents.message` after:
 * `seq`, the number of the last message here (0 when empty), tells them apart.
 */
export type SessionTranscript = { messages: AgentMessage[]; seq: number };

/** `parent` is set when a subagent produced the message: the tool call that started it. */
/** A place in the agent's own conversation a run can continue from. */
export interface ResumePoint {
  conversation: string;
  message: string;
}

export type AgentMessage =
  /** `at_ms`: when Ovra got it, ms since the Unix epoch; absent in transcripts saved before. */
  | { kind: "user_text"; text: string; from: MessageFrom; at_ms?: number }
  | { kind: "assistant_text"; text: string; parent?: string; at_ms?: number }
  /** `name` and `input` are the agent's own; `call` is what the call does in shared terms (absent from a core before it: read as `other`). */
  | { kind: "tool_use"; id: string; name: string; input: unknown; call?: ToolCall; parent?: string }
  | { kind: "tool_result"; tool_use_id: string; output: string; is_error: boolean; parent?: string }
  /** `point`: where the agent's conversation stood at the turn's end (docs/specs/rewind.md). */
  | { kind: "turn_end"; usage: TurnUsage; point?: ResumePoint }
  /**
   * The person went back to before turn `turn`: the files were set back and the conversation continues from `point`
   * (none: anew); `kept`: only the files went back (docs/specs/rewind.md).
   */
  | { kind: "went_back"; turn: number; point?: ResumePoint; kept?: boolean }
  /** The person undid the last go-back. */
  | { kind: "went_back_undone" }
  /** The person stopped the turn before it finished; no failure. */
  | { kind: "interrupted" }
  /** The agent summarized the conversation to make room in its context: details from before may be gone. */
  | { kind: "compacted"; trigger: CompactTrigger; tokens_before?: number }
  /** The agent started a new conversation (`/clear`, or a fresh context after a plan): it remembers nothing from before. */
  | { kind: "cleared" }
  /** Ovra stopped `program`, which waited `seconds` for keys at a terminal nobody has; the agent is told too. */
  | { kind: "command_stopped"; program: string; seconds: number }
  /** What the agent's process started with; recorded at each start and when it changes. */
  | { kind: "started"; passport: SessionPassport }
  | { kind: "error"; message: string }
  /** The turn hit the plan's usage limit, which resets at `resets_at_ms`; Ovra continues then. */
  | { kind: "plan_limit"; resets_at_ms: number; message: string }
  /** The person changed the words of their own message `back` places before this one (docs/specs/edit-message.md). */
  | { kind: "edited"; back: number; text: string }
  /**
   * A reaction to the message `back` places before this one: the person's to the agent's text, or the agent's to a
   * message it got; `off`: taken back (docs/specs/reactions.md).
   */
  | {
      kind: "reacted";
      back: number;
      emoji: string;
      by: ReactedBy;
      off?: boolean;
    };

/** Who reacted to a message. */
export type ReactedBy = "person" | "agent";

/** One reaction to a line of the Coordinator's conversation. */
export type Reaction = { emoji: string; by: ReactedBy };

/** Why an agent compacted its context: it was full, or someone asked (`/compact`). */
export type CompactTrigger = "auto" | "manual";

/** What an agent's process really ran with ("session passport"); what the agent does not say is absent. */
export type SessionPassport = {
  /** The agent's own version, such as Claude Code's `2.1.331`. */
  version?: string;
  /** The model, by the agent's own name for it. */
  model?: string;
  /** Instruction files read at the start, relative to its folder; `~/` for the account's folder. */
  rules?: string[];
  /** The project's own MCP servers and how each started (`connected`, `failed`, ...). */
  servers?: { name: string; status: string }[];
  /** Commands and skills a message can start with (`/name`), without the slash; terminal-only ones left out. */
  commands?: string[];
};

/** Whether an agent can run on this machine. */
export type AgentSetup = {
  /** The executable the user chose; `null` searches the usual places. */
  path: string | null;
  /** The executable that was checked, if one was found. */
  executable: string | null;
  version: string | null;
  state: SetupState;
  /** Where usage is billed, when the agent says. */
  billing: Billing | null;
  /** `ANTHROPIC_API_KEY` is set for agents: Claude Code bills that key instead of a subscription. */
  api_key_in_env: boolean;
  /** How to install the program where the core runs, when it is not found: one command for that OS. */
  install?: InstallHint;
};

/** One install command and the terminal to paste it in. */
export type InstallHint = { terminal: InstallTerminal; command: string };

/** Where the install command runs. Closed set: the UI says how to open each. */
export type InstallTerminal = "mac_terminal" | "terminal" | "powershell";

/** Who pays for an agent's usage. Closed set: the UI explains each one. */
export type Billing = { kind: "subscription" } | { kind: "api_key" } | { kind: "cloud"; provider: string };

/** Closed set: the UI explains each one. */
export type SetupState =
  | { state: "ready" }
  | { state: "not_found" }
  | { state: "outdated"; minimum: string }
  | { state: "too_new"; below: string }
  | { state: "signed_out" }
  /** The sandbox keeps agents from the keychain and this account has no login file yet: `agents.sign_in` fixes it. */
  | { state: "signed_out_in_sandbox" }
  | { state: "broken"; message: string };

/** An account of one provider; for Claude, a Claude Code configuration folder with its own sign-in, given to claude as CLAUDE_CONFIG_DIR. */
export type Account = {
  /** Whose account it is; accounts saved before providers existed are Claude's. */
  provider: AgentKind;
  /** Chosen by the core when added (send ""); `"default"` for the default account, which runs claude as the user set it up. */
  id: string;
  name: string;
  /** Full path of its configuration folder; null (the default account only): Claude Code's own folder. */
  config_dir: string | null;
};

/** One account and whether it is ready to run sessions. */
export type AccountState = { account: Account; setup: AgentSetup };

export type AccountsOverview = {
  /** The default account first. */
  accounts: AccountState[];
  /** Configuration folders found on this computer that no account uses yet: suggestions only. */
  found: string[];
  /** The asked project's own account, over `default_account`; null when it has none or no project was asked about. */
  project_account: string | null;
  /** The account every project starts with unless it has its own; null for the built-in default account. */
  default_account: string | null;
};

/** The project's own agent configuration, which loads only once the project is trusted. */
export type ProjectAgentConfig = {
  /** Changes with anything that would load, even contents the items do not show. */
  fingerprint: string;
  items: ConfigItem[];
};

/**
 * What would load now, next to what the user trusted (`null`: not trusted).
 * Different fingerprints mean the settings changed, and they do not load
 * until the user trusts them again.
 */
export type ProjectConfigReview = { current: ProjectAgentConfig; trusted: ProjectAgentConfig | null };

export type ConfigItem = {
  /** Relative to the project root. */
  path: string;
  kind: ConfigKind;
  /** Hook commands, `NAME = value` variables (secrets masked), rules or names. */
  entries: string[];
};

/** `hooks`, `helpers`, `plugins` and `servers` run code on the user's machine; `broad_allow_rules` skip Ovra's approvals. */
export type ConfigKind =
  | "hooks"
  | "helpers"
  | "plugins"
  /** MCP servers the agent starts. */
  | "servers"
  | "env"
  /** Whole tools or any shell command allowed without asking: Ovra's approvals no longer see them. */
  | "broad_allow_rules"
  | "allow_rules"
  | "settings"
  | "agents"
  | "commands"
  | "skills"
  | "unreadable";

/** What an agent has written of its current message so far, with the `seq` of its last piece. */
export interface WrittenSoFar {
  session: SessionId;
  text: string;
  seq: number;
}

export type AgentsRequest =
  | { method: "agents.providers" }
  | { method: "agents.setup"; params: { agent: AgentKind } }
  /** `path: null` clears the chosen executable. Answers `agents.setup`. */
  | { method: "agents.set_path"; params: { agent: AgentKind; path: string | null } }
  | { method: "agents.accounts"; params: { project: ProjectId | null } }
  /** `id: ""` adds an account. Answers `agents.accounts`. */
  | { method: "agents.save_account"; params: { account: Account } }
  /** Projects that used it go back to the default account. Answers `agents.accounts`. */
  | { method: "agents.remove_account"; params: { id: string } }
  /** Runs the account's own sign-in for sandboxed agents, which opens the browser, and waits for it to end. Answers `agents.accounts`. */
  | { method: "agents.sign_in"; params: { account: string } }
  /** The account every project starts with unless it has its own; "default" keeps the built-in account as the choice, `null` clears the choice. Answers `ok`. */
  | { method: "agents.set_default_account"; params: { account: string | null } }
  /** The project's own account, over the default one; `account: null` goes back to the default account. With no default chosen, the account most projects picked becomes it. Answers `ok`. */
  | { method: "agents.set_project_account"; params: { project: ProjectId; account: string | null } }
  | { method: "agents.project_config"; params: { project: ProjectId } }
  | { method: "agents.list"; params: { project: ProjectId } }
  /** Sessions of every project, or of `project`, with every word of `query`; newest activity first, at most 200. */
  | { method: "agents.history"; params: { query: string; project?: ProjectId | null } }
  | {
      method: "agents.start";
      /** `account`: a `Account.id`; null or left out uses the project's. */
      params: {
        project: ProjectId;
        agent: AgentKind;
        mode: SessionMode;
        prompt: string;
        account?: string | null;
        /** What the person added with `@`; it follows the prompt as Ovra's message. */
        context?: ContextItem[];
        /** Research only: no WebSearch either, for prompts that carry other people's text (ADR 0013). */
        no_web?: boolean;
        /** Claude only: the model to ask for; left out runs the account's default. */
        model?: AgentModel;
        /** Claude only: its effort and context, and Settings' ceiling. */
        levels?: TaskLevels;
        /** Direct only: proposes a plan first and changes no file until the person approves it. */
        plan_first?: boolean;
        /** Research only: an open review item of the project, whose own folder the session reads. */
        review?: ReviewId;
        /** The task's access level (`SessionInfo.access`); left out takes the project's as it starts. Not above this machine's cap. */
        access?: AccessLevel;
      };
    }
  | { method: "agents.send"; params: { session: SessionId; text: string; context?: ContextItem[] } }
  /** Sends once the running turn ends, or now if none runs; `conflict` when 10 already wait. */
  | { method: "agents.queue"; params: { session: SessionId; text: string; context?: ContextItem[] } }
  /**
   * A side question about a running task (`docs/specs/side-questions.md`): answered from the
   * conversation so far, without tools, in a branch the session never sees. Not kept.
   * `conflict` once the task ended or while another one is answered.
   */
  | { method: "agents.aside"; params: { session: SessionId; question: string } }
  /**
   * New text for lines `from_line` to `to_line` (1-based, whole lines) of `path`, as `ask` says
   * (`docs/specs/inline-edit.md`). `text` is the file as the editor shows it; the agent never
   * writes the file. `unavailable` where Claude runs in a terminal.
   */
  | {
      method: "agents.edit";
      params: {
        project: ProjectId;
        path: string;
        text: string;
        from_line: number;
        to_line: number;
        ask: string;
        /** The person chose Send anyway. */
        confirmed?: boolean;
      };
    }
  /** `not_found` once it was sent. */
  | { method: "agents.unqueue"; params: { session: SessionId; id: number } }
  /** Ovra no longer continues the session by itself when its plan's limit resets. */
  | { method: "agents.cancel_plan_wait"; params: { session: SessionId } }
  | { method: "agents.context"; params: { session: SessionId } }
  /** The end of what a background command wrote; `conflict` once the session ended. */
  | { method: "agents.background_output"; params: { session: SessionId; job: string } }
  /** Stops one background command or subagent; the session goes on. */
  | { method: "agents.stop_background"; params: { session: SessionId; job: string } }
  | { method: "agents.plan_usage"; params: { session: SessionId } | { account: string } }
  /** Lets a planning session change files and tells it to go ahead; `conflict` while a turn runs. */
  | { method: "agents.approve_plan"; params: { session: SessionId } }
  | { method: "agents.rename"; params: { session: SessionId; title: string } }
  /** Sets the task's kind for good; `bad_request` for a word not in `TaskKind`. */
  | { method: "agents.set_kind"; params: { session: SessionId; kind: TaskKind } }
  /** Goes on with tasks the person stopped (the Undo of "Stop all"); answers `agents.resumed`. */
  | { method: "agents.go_on"; params: { sessions: SessionId[] } }
  | { method: "agents.resume"; params: { session: SessionId; prompt: string } }
  /** The project's conversations with Claude Ovra did not start, newest first; those taken in are left out. */
  | { method: "agents.from_terminal"; params: { project: ProjectId } }
  /** A stopped task in the main checkout whose next message continues conversation `id`; `not_found` for an unlisted id. */
  | { method: "agents.take_from_terminal"; params: { project: ProjectId; id: string } }
  /** A terminal in the session's folder running the agent's command to continue there; `conflict` while it runs. */
  | { method: "agents.continue_in_terminal"; params: { session: SessionId; size: TermSize } }
  /** Continues the sessions Ovra's quit cut off: `session`, or all of `project`'s, coordinators first. Answers `agents.resumed`. */
  | { method: "agents.resume_interrupted"; params: { project: ProjectId; session?: SessionId } }
  /** The person reacts to the agent's message `seq` (as `agents.message` numbers it), or takes it back (`on` false). */
  | { method: "agents.react"; params: { session: SessionId; seq: number; emoji: string; on: boolean } }
  /** The person edits their own message `seq` to `text`; the agent gets a note (docs/specs/edit-message.md). */
  | { method: "agents.edit_sent"; params: { session: SessionId; seq: number; text: string } }
  /**
   * The sessions whose text this window shows as it is written: it then hears all their
   * `agents.text_delta`, of the others only the first of each message. Replaces what it watched.
   */
  | { method: "agents.watch_text"; params: { sessions: SessionId[] } }
  | { method: "agents.interrupt"; params: { session: SessionId } }
  /**
   * Sets the level of the session's task: its coordinator and every part (ADR 0019). Computer only.
   * A waiting request stays waiting unless `run_waiting` names it; those are allowed once. `bad_request`
   * for a level above this machine's cap or an id not waiting in the task, and then nothing changes.
   */
  | { method: "agents.set_access"; params: { session: SessionId; level: AccessLevel; run_waiting?: PermissionId[] } }
  | { method: "agents.grant"; params: { session: SessionId; path: string; write?: boolean } }
  | { method: "agents.revoke"; params: { session: SessionId; path: string } }
  /** Adds an item of an agreement the person accepted to the session's task. */
  | { method: "agents.agree"; params: { session: SessionId; item: Agreed } }
  /**
   * The person's model, effort and context for the session's task: every session of it, running ones from their
   * next message; the coordinator no longer picks. Claude only.
   */
  | { method: "agents.set_level"; params: { session: SessionId; level: Level } }
  | { method: "agents.stop"; params: { session: SessionId } }
  | { method: "agents.transcript"; params: { session: SessionId } }
  | { method: "agents.capacity"; params: { project: ProjectId } }
  | { method: "agents.limit" }
  /** Refused (`bad_request`) outside `min`..`max`; queued workers start if it rose. */
  | { method: "agents.set_limit"; params: { limit: number } }
  | { method: "agents.research_limit" }
  /** Refused (`bad_request`) outside `min`..`max` (ADR 0013). */
  | { method: "agents.set_research_limit"; params: { limit: number } }
  /** Whether Claude sessions start in a terminal (`docs/specs/claude-terminal-fallback.md`). */
  | { method: "agents.terminal" }
  /** For sessions started from now on; sends `agents.terminal_changed`. */
  | { method: "agents.set_terminal"; params: { on: boolean } }
  /** The two switches of the person's environment (`docs/specs/person-env.md`). */
  | { method: "agents.person_env" }
  /** For sessions started from now on. */
  | { method: "agents.set_person_env"; params: PersonEnvSwitches }
  /** Access switches set at the computer (ADR 0032, switches). */
  | { method: "agents.access_switches" }
  /** Sets the switches named, keeping the others; a task above the level they now allow comes down to it. */
  | { method: "agents.set_access_switches"; params: Partial<AccessSwitches> }
  /** The kept tail of a terminal session's screen and the `seq` of the last `agents.screen` event in it. */
  | { method: "agents.screen"; params: { session: SessionId } }
  /** Keys the person typed; refused (`unavailable`) for a session without a terminal. */
  | { method: "agents.screen_input"; params: { session: SessionId; data: string } }
  | { method: "agents.screen_resize"; params: { session: SessionId; size: TermSize } }
  /** Newest first. */
  | { method: "agents.checkpoints"; params: { session: SessionId } }
  /** Refused (`conflict`) while a turn runs; `not_found` for a dropped turn. */
  | { method: "agents.go_back"; params: { session: SessionId; turn: number } }
  /** Until the next turn starts. */
  | { method: "agents.undo_go_back"; params: { session: SessionId } };

export type AgentsResponse =
  | { type: "agents.providers"; data: ProviderInfo[] }
  | { type: "agents.watch_text"; data: WrittenSoFar[] }
  | { type: "agents.setup"; data: AgentSetup }
  | { type: "agents.accounts"; data: AccountsOverview }
  | { type: "agents.project_config"; data: ProjectConfigReview }
  | { type: "agents.list"; data: SessionInfo[] }
  | { type: "agents.history"; data: HistoryEntry[] }
  | { type: "agents.session"; data: SessionInfo }
  | { type: "agents.from_terminal"; data: TerminalConversation[] }
  | { type: "agents.in_terminal"; data: { terminal: TerminalId } }
  | { type: "agents.transcript"; data: SessionTranscript }
  | { type: "agents.capacity"; data: AgentCapacity }
  | { type: "agents.limit"; data: AgentLimit }
  | { type: "agents.research_limit"; data: AgentLimit }
  | { type: "agents.terminal"; data: { on: boolean } }
  | { type: "agents.person_env"; data: PersonEnvSwitches }
  | { type: "agents.access_switches"; data: AccessSwitches }
  | { type: "agents.screen"; data: { data: string; seq: number } }
  | { type: "agents.checkpoints"; data: Checkpoint[] }
  | { type: "agents.resumed"; data: { resumed: SessionId[]; left: NotResumed[] } }
  | { type: "agents.went_back"; data: { restored: string[]; conflicts: string[]; can_undo: boolean } }
  | { type: "agents.undid_go_back"; data: { restored: string[]; conflicts: string[] } }
  /** The new text of the lines `agents.edit` named. */
  | { type: "agents.edited"; data: { text: string } }
  /** `agents.edit` sent nothing: the file needs the person's Send anyway. */
  | { type: "agents.edit_needs_include"; data: { warning: ContextWarning } }
  /** The answer to `agents.aside`, Markdown. */
  | { type: "agents.aside"; data: { answer: string } }
  | { type: "agents.context"; data: ContextBreakdown }
  | { type: "agents.background_output"; data: BackgroundOutput }
  | { type: "agents.plan_usage"; data: { windows: PlanWindow[] } };

/** The methods of going back to an earlier turn (`docs/specs/checkpoints.md`). */
export type CheckpointMethod = "agents.checkpoints" | "agents.go_back" | "agents.undo_go_back";

/** The methods of conversations from a terminal (`docs/specs/terminal-sessions.md`). */
export type TerminalConversationMethod =
  | "agents.from_terminal"
  | "agents.take_from_terminal"
  | "agents.continue_in_terminal";

export type TerminalConversationResponseFor<M extends TerminalConversationMethod> = M extends "agents.from_terminal"
  ? Extract<AgentsResponse, { type: "agents.from_terminal" }>
  : M extends "agents.take_from_terminal"
    ? Extract<AgentsResponse, { type: "agents.session" }>
    : Extract<AgentsResponse, { type: "agents.in_terminal" }>;

/** The response a checkpoint method resolves to. */
export type CheckpointResponseFor<M extends CheckpointMethod> = M extends "agents.checkpoints"
  ? Extract<AgentsResponse, { type: "agents.checkpoints" }>
  : M extends "agents.go_back"
    ? Extract<AgentsResponse, { type: "agents.went_back" }>
    : Extract<AgentsResponse, { type: "agents.undid_go_back" }>;

/** Both off by default: a session without a sandbox gets the person's environment, except Claude's own login, and the project's keys as their variables. */
export interface PersonEnvSwitches {
  /** "Hide my environment from agents": only what the sandboxes keep. */
  hide_env: boolean;
  /** "Keys only through the proxy": never a key as a variable. */
  keys_proxy_only: boolean;
}

/** Access switches, all off by default. */
export interface AccessSwitches {
  /** "Change access from the phone": a paired phone sets a task's level, Bypass too, asked for or not. */
  phone_access: boolean;
  /** "Bypass on this machine": on a remote machine, Bypass; without it, Auto at most. */
  machine_bypass: boolean;
  /** "Run without a sandbox": on a remote machine without one, agents run, and below Auto as Auto. */
  machine_unsandboxed: boolean;
}

/** How many agents may work at once in each project, and the range to choose from. */
export interface AgentLimit {
  limit: number;
  default: number;
  min: number;
  max: number;
}

export type AgentsEvent =
  /** The person changed the limit; ask for capacities again. */
  | { type: "agents.limit_changed"; data: AgentLimit }
  | { type: "agents.research_limit_changed"; data: AgentLimit }
  /** Clients ask for providers again. */
  | { type: "agents.terminal_changed"; data: { on: boolean } }
  /** What a terminal session drew next (raw terminal output); `seq` at most the `agents.screen` answer's is not new. */
  | { type: "agents.screen"; data: { session: SessionId; data: string; seq: number } }
  /** `seq`: the message's number in the session, from 1, counting every message ever added. */
  | { type: "agents.message"; data: { session: SessionId; message: AgentMessage; seq: number } }
  /** `since_ms`, `activity` and `access` as in `SessionInfo`, in the new state. */
  | {
      type: "agents.status";
      data: {
        session: SessionId;
        project: ProjectId;
        status: AgentStatus;
        since_ms?: number;
        activity?: Activity;
        access?: AccessLevel;
      };
    }
  /** What the session left running in the background changed (`SessionInfo.background`). */
  | { type: "agents.background"; data: { session: SessionId; jobs: BackgroundJob[] } }
  /** What a working session is doing changed while its status stayed (`null`: between tool calls). */
  | { type: "agents.activity"; data: { session: SessionId; activity: Activity | null } }
  /** The agent said who pays for the session (`SessionInfo.billing`). */
  | { type: "agents.billing"; data: { session: SessionId; billing: Billing } }
  /** The runtime said how it runs the session's process (`SessionInfo.sandbox`; null: without a sandbox). */
  | { type: "agents.sandbox"; data: { session: SessionId; sandbox: SandboxReport | null } }
  /**
   * The next piece of the assistant text the agent is writing now, for display
   * only: the complete `assistant_text` message replaces it.
   */
  /** `seq` counts the session's pieces: one at or below what `agents.watch_text` answered is in that text. */
  | { type: "agents.text_delta"; data: { session: SessionId; text: string; seq: number } }
  /** The session's queue changed (`SessionInfo.queue`). */
  | { type: "agents.queue"; data: { session: SessionId; queue: QueuedMessage[] } }
  /** The session entered or left plan first (`SessionInfo.planning`). */
  | { type: "agents.planning"; data: { session: SessionId; planning: boolean } }
  | { type: "agents.renamed"; data: { session: SessionId; title: string } }
  /** The task's kind changed (`SessionInfo.kind`). */
  | { type: "agents.kind"; data: { session: SessionId; kind: TaskKind } }
  /** The session's model, effort or context, or who set them, changed (`agents.set_level`). */
  | { type: "agents.level"; data: { session: SessionId; level: Level; pick?: LevelPick } }
  /** Ovra continues the session by itself at `until_ms`, or no longer will (absent). */
  | { type: "agents.plan_wait"; data: { session: SessionId; until_ms?: number | null; retry?: boolean } }
  /** A working session may be stuck, or no longer looks so (`null`). */
  | { type: "agents.stuck"; data: { session: SessionId; stuck: Stuck | null } };
