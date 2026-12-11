import type { AgentKind, AgentModel, SessionId } from "./agents";
import type { ContextItem } from "./context";
import type { TaskLevels } from "./levels";
import type { AccessLevel } from "./policy";
import type { ProjectId } from "./projects";
import type { ChangeKind, ReviewId } from "./review";
import type { ServerId } from "./servers";

export type TaskId = string;

/** A worker's `push` waiting for the person: the `input` of a permission request whose `tool` is `Push` (`docs/specs/agent-push.md`). */
export type PushPlan = {
  /** The remote's name, such as `origin`. */
  remote: string;
  /** The host its URL names, if Ovra could read it. */
  host?: string;
  branch: string;
  /** The remote has no such branch yet: it starts from `base`. */
  new_branch: boolean;
  /** What a new branch starts from, on the same remote. */
  base?: string;
  /** The commit the push builds on. */
  onto: string;
  /** The one commit Ovra made of the worker's changes. */
  commit: string;
  /** Written by the agent. */
  message: string;
  /** The files the commit changes on top of `onto`. */
  files: PushedFile[];
  /** A shared branch such as `main`: only a rule naming it exactly pushes to it without asking. */
  protected_branch: boolean;
  /** The worker's own branch; any other is pushed to without asking only by a rule naming it exactly. */
  own_branch?: boolean;
};

export type PushedFile = {
  path: string;
  kind: ChangeKind;
  from?: string;
  additions: number;
  deletions: number;
};

export type TaskLimits = {
  /** Workers that may run at once (default 3). */
  max_workers: number;
  /** Spending cap for all of the task's sessions, in millionths of a dollar. */
  budget_micro_usd: number | null;
};

export type Worker = {
  session: SessionId;
  /** The label the coordinator gave it. */
  name: string;
  branch: string;
  /** Absolute path of its worktree. */
  worktree: string;
  /** Why its worktree stays although its task ended (for example ignored files such as `.env`). */
  kept: string | null;
  /** Its worktree's setup while it runs and after it failed; null without setup or once it succeeded (absent from older cores). */
  setup?: SetupProgress | null;
  /** Its worktree's size on disk; null until counted (absent from older cores). */
  disk?: DiskUsage | null;
  /** Why it waits queued although a place may be free (too little disk space for its worktree); absent from older cores. */
  waiting?: string | null;
  /** Paths copied into its worktree through `.worktreeinclude`, relative, shallowest first, at most 100 (absent from older cores). */
  included?: string[];
  /** Its copies of the task's linked repositories (`docs/specs/multi-repo.md`); absent for one. */
  repos?: LinkedCopy[];
  /** The most access its template allows (ADR 0033); absent without one. */
  access_cap?: AccessLevel;
};

/** A worker's copy of one linked repository. */
export type LinkedCopy = {
  project: ProjectId;
  /** Absolute path of its worktree in that repository. */
  worktree: string;
  branch: string;
};

/** Where a worktree's setup steps (`.ovra/worktree.json`) are. */
export type SetupProgress = {
  /** The step that runs, or that failed, from 0. */
  step: number;
  steps: number;
  /** That step's program and arguments, for people. */
  command: string;
  /** The last lines of its output (at most 50). */
  log: string[];
  /** Why it failed or timed out; null while it runs. */
  failed: string | null;
  /** The project's setup steps were never allowed, or changed since: none ran. */
  allow?: SetupAllow;
};

/** Setup steps that wait for the person's Allow, by a fingerprint of the file and the files its steps name. */
export type SetupAllow = {
  fingerprint: string;
  /** Every step's program and arguments. */
  commands: string[];
};

/** A folder's size on disk. */
export type DiskUsage = {
  bytes: number;
  /** true: all counted, an upper bound ("up to"); false: counting stopped early ("more than"). */
  complete: boolean;
  /** Each file's own bytes were known, so blocks shared with the project count for nothing: no bound. */
  exact?: boolean;
};

/** A folder under Ovra's worktrees folder that no task knows; kept until the person removes it. */
export type Leftover = {
  /** Absolute path. */
  path: string;
  /** null when it could not be counted. */
  disk: DiskUsage | null;
};

/** What a project's task copies take on disk: its tasks' and the copy made ahead, not leftovers. */
export type Copies = {
  /** null without a worktrees folder. */
  disk: DiskUsage | null;
  /** Tasks whose agents all stopped that still have a copy: the ones Clean up ends. */
  stopped: number;
  /** The project's git history, which every copy reads and none holds again; absent without copies. */
  history?: DiskUsage;
  /** After orchestration.clean_up: each task whose copies stayed, with why; absent otherwise. */
  kept?: KeptCopy[];
};

/** A task whose copy Clean up left, and why. */
export type KeptCopy = {
  task: TaskId;
  /** The task's coordinator (its own agent for a solo task): what the window opens and names. */
  coordinator: SessionId;
  why: KeptWhy;
};

export type KeptWhy =
  | { kind: "working" }
  | { kind: "changes" }
  | { kind: "partly_kept" }
  | { kind: "can_undo" }
  | { kind: "pull_request" }
  | { kind: "server" }
  | { kind: "linked" }
  /** Files only the copy holds, in git's words. */
  | { kind: "git"; reason: string };

/** A project's copy made and set up ahead, which the next task takes (docs/specs/ready-copy.md). */
export type ReadyCopy = {
  /** The project's copies run setup steps; without them no copy is made ahead. */
  needed: boolean;
  /** Ovra keeps one: the person's choice, or by default unless setup is heavy. */
  on: boolean;
  state: "none" | "making" | "ready";
  /** Its size on disk once it is ready. */
  disk?: DiskUsage;
  /** Setup steps Ovra suggests from the lockfiles while the project has none, each a program and its arguments. */
  suggested?: string[][];
};

/** A worker the coordinator asked for that could not start. */
export type FailedWorker = {
  /** The label the coordinator gave it. */
  name: string;
  /** Why it did not start, in words for people. */
  reason: string;
};

export type Task = {
  id: TaskId;
  project: ProjectId;
  /** `null` for one agent in its own copy (`solo`). */
  coordinator: SessionId | null;
  workers: Worker[];
  /** Workers that never started, so they have no session to show (absent from older cores). */
  failed?: FailedWorker[];
  limits: TaskLimits;
  spent_micro_usd: number;
  /** Another attempt at that solo task's prompt (`docs/specs/attempts.md`); absent otherwise. */
  attempt_of?: TaskId;
  /** The solo task it follows (`docs/specs/task-after-task.md`); absent otherwise. */
  after?: After;
  /** Where the task it follows stands; absent once that one was kept, and without `after`. */
  after_state?: AfterState;
  /** The lead's plan as steps worded for the task (`set_steps`, ADR 0028); absent without one. */
  steps?: Step[];
  /** The task of another project an agent started it for (`start_task`): listed under that task; absent otherwise. */
  serves?: Serves;
};

/** The task, of another project, that a task was started for. */
export type Serves = { project: ProjectId; task: TaskId };

/** One step of a task's plan: done, being worked on now, or next. */
export type Step = { text: string; state: "done" | "now" | "next" };

/** A solo task that follows another one (`docs/specs/task-after-task.md`). */
export type After = {
  /** The solo task it follows, of the same project. */
  task: TaskId;
  /** `on_top`: starts now in a copy of that task's work; `after_keep`: starts from the project once that task is kept. */
  start: "on_top" | "after_keep";
};

/**
 * `waits`: queued without a copy until that task is kept; `keep_first`: its own keep waits for that task's;
 * `discarded`: that task's changes were discarded, the person starts it from the project or drops it.
 */
export type AfterState = "waits" | "keep_first" | "discarded";

export type ShowTarget =
  | { kind: "file"; path: string; line: number | null }
  | { kind: "agent"; session: SessionId }
  | { kind: "review"; id: ReviewId }
  /** A ready dev server of the asking agent's work dir, shown in that agent's task (its Preview). */
  | { kind: "server"; id: ServerId; session: SessionId }
  /** An `.html` page of the asking agent's work dir, shown in that agent's task's Preview (`servers.page`). */
  | { kind: "page"; path: string; session: SessionId }
  /** An `.html` page of the project's own folder, shown in the project's Preview beside the Coordinator conversation. */
  | { kind: "project_page"; path: string };

export type OrchestrationRequest =
  | {
      method: "orchestration.start";
      params: {
        project: ProjectId;
        prompt: string;
        limits?: TaskLimits;
        context?: ContextItem[];
        /** The provider that works on it; `claude` when left out. */
        agent?: AgentKind;
        /** One agent in its own worktree, without a coordinator. */
        solo?: boolean;
        /** With `solo`: one more attempt at that first solo task, at most three per prompt. */
        attempt_of?: TaskId;
        /** Claude only: the model its sessions ask for; a coordinator's workers use their coordinator's. */
        model?: AgentModel;
        /** Claude only: the effort, context and ceiling of its sessions (`docs/specs/model-effort.md`). */
        levels?: TaskLevels;
        /** With `solo`: proposes a plan first and changes no file until the person approves it. */
        plan_first?: boolean;
        /** With `solo`: other projects the worker changes too, each in its own copy, at most three. */
        repos?: ProjectId[];
        /** The task's access level, `SessionInfo.access` of each of its sessions; left out takes the project's as it starts. */
        access?: AccessLevel;
        /** The person told the Coordinator: the prompt and how starting went join the project's conversation (`coordinator.*`). */
        from_coordinator?: boolean;
        /** With `solo`: the task it follows (`docs/specs/task-after-task.md`). */
        after?: After;
      };
    }
  | { method: "orchestration.list"; params: { project: ProjectId } }
  | { method: "orchestration.stop"; params: { task: TaskId } }
  /** Retry, or with `skip_setup` Start anyway, a worker whose setup failed. */
  | { method: "orchestration.retry_setup"; params: { session: SessionId; skip_setup?: boolean; allow?: string } }
  | { method: "orchestration.leftovers"; params: { project: ProjectId } }
  | { method: "orchestration.remove_leftover"; params: { project: ProjectId; path: string } }
  | { method: "orchestration.copies"; params: { project: ProjectId } }
  /** Ends the tasks whose agents all stopped, so their copies go once nothing waits; answers `orchestration.copies`. */
  | { method: "orchestration.clean_up"; params: { project: ProjectId } }
  | { method: "orchestration.ready"; params: { project: ProjectId } }
  /** The person's "Keep a copy ready"; answers `orchestration.ready`. */
  | { method: "orchestration.set_ready"; params: { project: ProjectId; on: boolean } }
  /** The person's Use on the suggested setup steps: writes `.ovra/worktree.json`; answers `orchestration.ready`. */
  | { method: "orchestration.use_setup"; params: { project: ProjectId } }
  /** Ends the link to the task it follows: `drop` stops it and discards its changes, else it starts from the project. */
  | { method: "orchestration.unlink"; params: { task: TaskId; drop?: boolean } };

export type OrchestrationResponse =
  | { type: "orchestration.task"; data: Task }
  | { type: "orchestration.list"; data: Task[] }
  | { type: "orchestration.leftovers"; data: Leftover[] }
  | { type: "orchestration.ready"; data: ReadyCopy }
  | { type: "orchestration.copies"; data: Copies };

export type OrchestrationEvent =
  | { type: "orchestration.changed"; data: { project: ProjectId; task: TaskId } }
  /** An agent asked to show something (`open_in_ui`). */
  | { type: "orchestration.show"; data: { project: ProjectId; target: ShowTarget } };
