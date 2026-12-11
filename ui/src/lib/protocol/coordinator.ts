// Mirrors crates/protocol/src/coordinator.rs (docs/specs/redesign-list.md).

import type { Activity, AgentKind, AgentModel, NotResumed, Reaction, SessionId } from "./agents";
import type { ContextItem } from "./context";
import type { TaskLevels } from "./levels";
import type { TaskId } from "./orchestration";
import type { AccessLevel } from "./policy";
import type { ProjectId } from "./projects";
import type { ReviewState } from "./review";
import type { Setting } from "./team";

/** What one line of the Coordinator conversation says. */
export type Said =
  /** The person's message: the Coordinator answers it itself, or it is the prompt of the task it starts; `context`: what they attached with `@`; `edited`: they changed its words since. */
  | { kind: "you"; text: string; context?: ContextItem[]; edited?: boolean }
  /** The Coordinator answered the person's line `reply_to` itself, in Markdown (docs/specs/coordinator-answers.md). */
  | { kind: "reply"; reply_to: number; text: string }
  /** A task started for the person's line `reply_to`; its title is its session's name. `again`: the stopped task it starts again. */
  | { kind: "started"; reply_to: number; task: TaskId; session: SessionId; again?: SessionId }
  /** The task for the person's line `reply_to` could not start, in words for people. */
  | { kind: "not_started"; reply_to: number; message: string }
  /** Tasks it started settled (docs/specs/coordinator-lead.md): what each came to, and those still working. */
  | {
      kind: "report";
      items: ReportItem[];
      working?: SessionId[];
      /** More settings held it back (daily reports, quiet hours): it counts as read, and the next digest names it. */
      quiet?: boolean;
    }
  /** The person's line `reply_to` was passed on, unchanged, to the running task led by `session`. */
  | { kind: "forwarded"; reply_to: number; task: TaskId; session: SessionId }
  /** The Coordinator of a group or of Home (`from`, called `name`) handed this project's Coordinator an ask (ADR 0038), answered as the person's line would be. */
  | { kind: "handed"; from: ProjectId; name: string; text: string }
  /** A group's or Home's Coordinator handed part of the person's line `reply_to` to `project`'s Coordinator (ADR 0038). */
  | { kind: "handed_to"; reply_to: number; project: ProjectId; text: string }
  /** The person's line `reply_to` asked to go on with stopped or failed work: the sessions continued, each at its own access level, and those that could not, with why. */
  | { kind: "resumed"; reply_to: number; sessions?: SessionId[]; not_resumed?: NotResumed[] }
  /** The person's line `reply_to` asked to stop tasks or agents (`STOP`), or to archive them too (`ARCHIVE`): what it stopped, tasks by their leads. */
  | { kind: "closed"; reply_to: number; sessions: SessionId[]; archived?: boolean }
  /** The person's line `reply_to` answered questions open on tasks' boards in words: the Coordinator sent each picked option as the person; `left`: what it could not send, with why. */
  | { kind: "answered"; reply_to: number; answers?: QuestionAnswer[]; left?: QuestionAnswer[] }
  /** A task asked the person a question the project's rules settle: the Coordinator sent `answer` for them at once, relying on `rule` (copied from the rules files); the person may still change it in the task. */
  | { kind: "decided"; task: TaskId; session: SessionId; question: string; answer: string; rule: string }
  /** Set to ask first (`decides: "asks"`): the task for the person's line `reply_to` waits for their `coordinator.start`. */
  | { kind: "proposed"; reply_to: number }
  /** The person started the conversation over: earlier lines stay, shown only when asked; the Coordinator no longer reads them. */
  | { kind: "fresh" }
  /** The Coordinator keeps note `note` for later conversations (ADR 0034); `text` as written then. */
  | { kind: "remembered"; note: number; text: string }
  /** A lesson from the day lessons waited for a Keep (ADR 0037, since amended): only old conversations have it; shown as nothing. */
  | { kind: "lesson"; reply_to: number; text: string }
  /** The Coordinator changed the project's plan (ADR 0034): what changed, in the person's words. */
  | { kind: "planned"; text: string }
  /** A task it started still works after `hours` (More settings, "Check in after"): it asks once whether to go on. */
  | { kind: "check_in"; task: TaskId; session: SessionId; hours: number }
  /** The Coordinator proposed setup changes in answer to line `reply_to`; nothing changes until `coordinator.apply_settings`. */
  | { kind: "settings"; reply_to: number; changes: Setting[] }
  /** Home's or a group's Coordinator drafted a skill for the person's own Claude (`SKILL`), for the account `project` runs with; saved only by `coordinator.apply_settings` on this line, never over one already there. */
  | { kind: "skill"; reply_to: number; project: ProjectId; name: string; text: string }
  /** The person applied the proposal (or saved the skill) on line `settings`. */
  | { kind: "applied"; settings: number }
  /** The lead of a task the Coordinator started finished step `done` of `of` (Reports: Each step). */
  | { kind: "step"; task: TaskId; session: SessionId; step: string; done: number; of: number }
  /** Once a day, or when quiet hours end: `settled` tasks were reported quietly since the last one, `waiting` of them need the person. */
  | { kind: "digest"; settled: number; waiting: number }
  /** Next steps the Coordinator offers after its reply to line `reply_to` (`NEXT` lines): each a message the person sends with one press. */
  | { kind: "next"; reply_to: number; steps: string[] }
  /** What the items of the Needs you in the Coordinator's reply to line `reply_to` are about, each with its press. */
  | { kind: "needs_acts"; reply_to: number; acts: NeedsAct[] }
  /** The person's 👍 or ✅ on the Coordinator's latest answer `to`: a yes it answers; the page shows only the reaction. */
  | { kind: "reacted"; to: number; emoji: string }
  /** The person edited their line `to` while the Coordinator answered nothing: it answers the edit; the page shows only "edited" on the line. */
  | { kind: "edited"; to: number };

/** One item of the Coordinator's Needs you (from 1): its press opens the first of `sessions`, or with `archive` archives them all. */
export type NeedsAct = { item: number; sessions: SessionId[]; archive?: boolean };

/** A project's plan, kept in `.ovra/plan.md` while the person keeps one (ADR 0034). */
export type Plan = {
  /** "Keep a plan". */
  on: boolean;
  goal?: string;
  done_means?: string;
  /** In order. */
  stops?: Stop[];
  /** Ideas not taken before any stop was set. */
  not_taken?: NotTaken[];
};

export type StopState = "done" | "now" | "next";

export type Stop = { title: string; state: StopState; not_taken?: NotTaken[]; tasks?: PlanTask[] };

export type NotTaken = { what: string; why: string };

export type PlanTask = { task: TaskId; title: string };

/** Work kept for later in a project (docs/specs/later.md, ADR 0039). */
export type LaterItem = {
  /** 1, 2, ... in the order the project's items were made. */
  id: number;
  /** At most 120 characters. */
  title: string;
  /** At most 2,000 characters. */
  note?: string;
  from: LaterFrom;
  at_ms: number;
  /** The person's line it was kept from ("Not now"). */
  line?: number;
};

/** Who put an item in Later: the person, the Coordinator or a task's lead (agent-written). */
export type LaterFrom = { kind: "you" } | { kind: "coordinator" } | { kind: "task"; task: TaskId; title: string };

/** What a note is about. */
export type MemoryKind = "preference" | "decision" | "fact" | "lesson";

/** One line the Coordinator keeps for every later conversation of a project (ADR 0034). */
export type Note = {
  /** 1, 2, ... in the order the project's notes were written. */
  id: number;
  kind: MemoryKind;
  /** At most 200 characters. */
  text: string;
  at_ms: number;
  /** The `remembered` line; notes from before the person started over are not shown. */
  line: number;
  /** The person's line the Coordinator was answering. */
  from?: number;
  /** What it is about, in a few words (ADR 0037); notes are grouped by it. */
  subject?: string;
};

/**
 * How much a project's Coordinator decides alone (ADR 0028); never the access level. `asks`: it asks before a task
 * and leaves the tasks' questions and Keep to the person; `balanced`: as Settings say; `alone`: it also takes a
 * question's recommendation after 30 minutes and keeps work whose check passed.
 */
export type Decides = "asks" | "balanced" | "alone";

/** A question in an `answered` line: the option sent, or why none was. */
export type QuestionAnswer = {
  task: TaskId;
  /** The session its task's page opens on. */
  session: SessionId;
  /** The question, as an agent wrote it. */
  question: string;
  /** The option sent, or, in `left`, why nothing was. */
  answer: string;
};

/** What a settled task came to. */
export type Outcome =
  /** Nothing to decide; `decided`: what the person did with its changes (none: it changed nothing). */
  | { state: "done"; decided?: ReviewState }
  | { state: "review" | "approval" | "question" }
  /** Its lead answered the person's words (an answer on a card, a line passed on) while its parts still work. */
  | { state: "replied" }
  /** Its lead failed; `retried` when Ovra had already resumed it once. */
  | { state: "failed"; message: string; retried: boolean };

/** One settled task in a report. */
export type ReportItem = {
  task: TaskId;
  /** Its lead: the session its page opens on. */
  session: SessionId;
  outcome: Outcome;
  /** The lead's last words (three sentences at most) or the open question; written by an agent. */
  text?: string;
  /** For a task whose work the person kept: the files that went into the project, by Ovra's own record. */
  kept?: string[];
  /** The person decided its changes themselves, not Ovra: a report of only these is no news. */
  by_you?: boolean;
  /** For a task that changed nothing (a question, a look-up), or its reply to the person's words: the lead's whole last message, Markdown; written by an agent. */
  answer?: string;
};

export type CoordinatorEntry = {
  /** 1, 2, ... in the order the project's lines were written. */
  id: number;
  /** ms since the Unix epoch. */
  at_ms: number;
  /** The person's reactions to a Coordinator's line, and the Coordinator's to the person's; absent when none. */
  reactions?: Reaction[];
} & Said;

export type CoordinatorThread = {
  /** Oldest first; the last 500. */
  entries: CoordinatorEntry[];
  /** The Coordinator's lines written since the person last read it. */
  unread: number;
  /** The person's lines the Coordinator is working out an answer to now; absent for none. */
  answering?: number[];
  /** How much it decides alone in this project. */
  decides?: Decides;
  /** When the person last read the conversation, in ms since the Unix epoch; absent before the first time. */
  read_at_ms?: number;
};

export type CoordinatorRequest =
  /** The conversation so far. */
  | { method: "coordinator.history"; params: { project: ProjectId } }
  /**
   * The person tells the Coordinator `text`: it answers itself (`reply`) or starts a task that splits into
   * parts. Answers once the person's line is written. A message that must run another way goes with
   * `orchestration.start` and `from_coordinator`.
   */
  | {
      method: "coordinator.send";
      params: {
        project: ProjectId;
        text: string;
        context?: ContextItem[];
        agent?: AgentKind;
        model?: AgentModel;
        levels?: TaskLevels;
        access?: AccessLevel;
        /** Claude only: the account to answer and work with; the project's when left out. */
        account?: string;
      };
    }
  /** The person saw every line so far. */
  | { method: "coordinator.read"; params: { project: ProjectId } }
  /** Stops the answer being written and the ones waiting for it; a task already started goes on. */
  | { method: "coordinator.stop"; params: { project: ProjectId } }
  /** Starts the conversation over with a `fresh` line, unless the last line is one. Nothing is deleted. */
  | { method: "coordinator.start_over"; params: { project: ProjectId } }
  /** Undo of a start over: the `fresh` line `id` goes, and the lines before it count again. */
  | { method: "coordinator.undo_start_over"; params: { project: ProjectId; id: number } }
  /** How much the Coordinator decides alone in `project`. */
  | { method: "coordinator.set_decides"; params: { project: ProjectId; decides: Decides } }
  /** Starts the task proposed for the person's line `reply_to`; the conversation says `started` or `not_started`. */
  | { method: "coordinator.start"; params: { project: ProjectId; reply_to: number } }
  /** "Not now" on the proposed task: a `not_started` line; `coordinator.start` still starts it. */
  | { method: "coordinator.not_now"; params: { project: ProjectId; reply_to: number } }
  /** Applies the changes proposed on line `id`, or saves the skill drafted there, once; `time_zone` for quiet hours. */
  | { method: "coordinator.apply_settings"; params: { project: ProjectId; id: number; time_zone?: string } }
  /** The person reacts to the Coordinator's line `id`, or takes it back; 👍 or ✅ on its latest answer also answers it. */
  | { method: "coordinator.react"; params: { project: ProjectId; id: number; emoji: string; on: boolean } }
  /** The person changes the words of their own line `id` (docs/specs/edit-message.md); the Coordinator hears of it. */
  | { method: "coordinator.edit"; params: { project: ProjectId; id: number; text: string } }
  /** What the Coordinator remembers, newest first. */
  | { method: "coordinator.notes"; params: { project: ProjectId } }
  /** The person's own words for note `id`; the next message starts a new conversation. */
  | { method: "coordinator.note_edit"; params: { project: ProjectId; id: number; text: string } }
  /** Forgets note `id`; the next message starts a new conversation without it. */
  | { method: "coordinator.forget"; params: { project: ProjectId; id: number } }
  /** Undo of a forget: `note` comes back as it was. */
  | { method: "coordinator.unforget"; params: { project: ProjectId; note: Note } }
  /** The project's plan, as its file says now. */
  | { method: "coordinator.plan"; params: { project: ProjectId } }
  /** "Keep a plan": off, the Coordinator no longer reads or changes it; the file stays. */
  | { method: "coordinator.set_plan"; params: { project: ProjectId; on: boolean } }
  /** What the project keeps for later, in the person's order. */
  | { method: "coordinator.later"; params: { project: ProjectId } }
  /** The person keeps `title` (and `note`) for later, last. */
  | { method: "coordinator.later_add"; params: { project: ProjectId; title: string; note?: string } }
  /** The person's own words for item `id`. */
  | { method: "coordinator.later_edit"; params: { project: ProjectId; id: number; title: string; note?: string } }
  /** Drops item `id`, no confirmation; `later_undrop` is its Undo. */
  | { method: "coordinator.later_drop"; params: { project: ProjectId; id: number } }
  | { method: "coordinator.later_undrop"; params: { project: ProjectId; id: number } }
  /** Moves item `id` before item `before`, or last. */
  | { method: "coordinator.later_move"; params: { project: ProjectId; id: number; before?: number } }
  /** Start: the title becomes the person's line and a task starts for it; the item leaves Later. */
  | { method: "coordinator.later_start"; params: { project: ProjectId; id: number } };

export type CoordinatorResponse =
  | { type: "coordinator.history"; data: CoordinatorThread }
  | { type: "coordinator.notes"; data: { notes: Note[] } }
  | { type: "coordinator.plan"; data: Plan }
  | { type: "coordinator.later"; data: { items: LaterItem[] } };

export type CoordinatorResponseFor<M extends CoordinatorRequest["method"]> = M extends "coordinator.history"
  ? Extract<CoordinatorResponse, { type: "coordinator.history" }>
  : M extends "coordinator.notes"
    ? Extract<CoordinatorResponse, { type: "coordinator.notes" }>
    : M extends "coordinator.plan"
      ? Extract<CoordinatorResponse, { type: "coordinator.plan" }>
      : M extends "coordinator.later"
        ? Extract<CoordinatorResponse, { type: "coordinator.later" }>
        : { type: "ok" };

/** A line was added, the line `removed` went (an undone start over), or (both absent) the person read it elsewhere. */
export type CoordinatorEvent =
  | {
      type: "coordinator.message";
      data: { project: ProjectId; entry?: CoordinatorEntry; removed?: number; unread: number; answering?: number[] };
    }
  /**
   * The answer to the person's line `reply_to` so far, as it is written, and the tool call it runs now
   * (`doing`); its `coordinator.message` ends it.
   */
  | {
      type: "coordinator.partial";
      /** With `at`, `text` follows the first `at` UTF-16 units of the answer so far; without it, `text` is all of it. */
      data: { project: ProjectId; reply_to: number; text: string; at?: number; doing?: Activity };
    }
  /** The notes changed; newest first. */
  | { type: "coordinator.notes"; data: { project: ProjectId; notes: Note[] } }
  /** The project's plan changed, or "Keep a plan" did. */
  | { type: "coordinator.plan"; data: { project: ProjectId; plan: Plan } }
  /** What the project keeps for later changed: all of it, in order. */
  | { type: "coordinator.later"; data: { project: ProjectId; items: LaterItem[] } };
