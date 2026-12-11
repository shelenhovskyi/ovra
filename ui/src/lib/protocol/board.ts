// Mirrors crates/protocol/src/board.rs: a task's board, where its agents,
// Ovra and the person leave claims, questions, answers and notes.

import type { AgentModel, AgreedTool } from "./agents";
import type { AgentEffort } from "./levels";
import type { AllowedHost } from "./netproxy";
import type { TaskId } from "./orchestration";
import type { AccessLevel, PolicyRule } from "./policy";
import type { ProjectId } from "./projects";
import type { ServerDef } from "./servers";

/** Why Ovra answered a question for the person: nobody answered in 30 minutes, or the project's rules settle it. */
export type Taken = "waited" | "rule";

/** What separates the picked options in an answer to a question that takes several (core `PICKED_SEPARATOR`). */
export const PICKED_SEPARATOR = "; ";

/** `b1`, `b2`, ... in the order entries were written, per task. */
export type EntryId = string;

/** Who wrote an entry. The core sets it from the caller, never from text. */
export type Author = { kind: "person" } | { kind: "coordinator" } | { kind: "worker"; name: string } | { kind: "ovra" };

/** Whom a question is for. */
export type Recipient = { kind: "person" } | { kind: "coordinator" } | { kind: "worker"; name: string };

/**
 * A question's answers to pick from (2 to 4), the one the asker recommends and why, what each leads
 * to, what the asker does meanwhile and what waits on it; absent for free text.
 */
export type Choices = {
  options?: string[];
  recommended?: number;
  /** The person may pick several options: the answer lists them, separated by `PICKED_SEPARATOR`. */
  multiple?: boolean;
  reason?: string;
  /** One line per option, in the same order. */
  consequences?: string[];
  meanwhile?: string;
  waits_on?: string;
  /** Changes the goal or cannot be undone: only the person answers it. */
  must_answer?: boolean;
  /** The request in one short line, for its card. */
  title?: string;
  /** An action for the person: the label of the button they press once it is done. No options with it. */
  done?: string;
  /** With `done`: what the person presses when they cannot do it. */
  fallback?: string;
  /** A settings request (`request_settings_change`): the changes the person's UI applies on one press. */
  settings?: SettingsChange[];
  /** The `settings` are an agreement (`propose_agreement`): what the task may use without asking. */
  agreement?: boolean;
  /** Agents' questions this one puts to the person: the person's answer reaches them too. */
  covers?: EntryId[];
  /** Why a question made from a lead's report asks: the report's words before its Needs you. Only Ovra sets it. */
  context?: string;
};

/**
 * One change an agent asks the person to make (docs/specs/settings-requests.md): a closed list, each
 * the change a Settings control makes. The asking task is the one whose board holds the request.
 */
export type SettingsChange =
  | { key: "task_access"; level: AccessLevel }
  /** Never `auto` or `bypass`. */
  | { key: "new_tasks_access"; level: AccessLevel }
  | { key: "rule"; rule: PolicyRule }
  /** For the asking task's browser alone, or with `commands` on the project's network list. */
  | { key: "site"; site: AllowedHost; commands?: boolean }
  | { key: "model"; model: AgentModel }
  | { key: "effort"; effort: AgentEffort }
  | { key: "agent_limit"; limit: number }
  | { key: "server"; server: ServerDef }
  /** A skill saved in the person's own Claude folder (`~/.claude/skills/<name>/SKILL.md`); `text` is the whole file. */
  | { key: "personal_skill"; name: string; text: string }
  /** A folder beyond the task's boundary; only Ovra asks for one, when the sandbox refused a command it. */
  | { key: "folder"; path: string; write?: boolean }
  /** One of Ovra's tools the task then uses without asking; only in an agreement. */
  | { key: "ovra_tool"; name: AgreedTool }
  /** Pushes to each part's own branch without asking; only in an agreement. */
  | { key: "push_branch" }
  /** One call Claude's auto mode stopped, run once; only Ovra asks for one, and applying it changes no setting. */
  | {
      key: "once";
      action: string;
      reason: string;
      summary?: string;
      /** The words one of Ovra's tools carries and `action` leaves out (a part's task), under Details. */
      text?: string;
      /** One of Ovra's tools the person may always allow in the project instead (an `auto` rule for it). */
      tool?: string;
    };

export type EntryBody =
  /** A worker takes these paths (relative, globs allowed). */
  | { kind: "claim"; worker: string; paths: string[]; note: string }
  /** The worker gives these paths back. */
  | { kind: "release"; worker: string; paths: string[] }
  | ({ kind: "question"; to: Recipient; text: string } & Choices)
  /** `taken`: only when Ovra answered in the person's place, and why (core `Taken`). */
  | { kind: "answer"; question: EntryId; text: string; taken?: Taken }
  | { kind: "note"; text: string }
  /** Something Ovra saw: an overlap, a review asked for, a stop. */
  | { kind: "ovra"; text: string };

export type BoardEntry = {
  id: EntryId;
  author: Author;
  body: EntryBody;
  /** When it was written, Unix time in milliseconds; missing on older entries. */
  at_ms?: number;
};

export type BoardRequest =
  /** The task's entries from index `since`, oldest first. */
  | { method: "board.list"; params: { task: TaskId; since?: number } }
  /** The person's note. */
  | { method: "board.post"; params: { task: TaskId; text: string } }
  /** The person's answer to a question. */
  | {
      method: "board.answer";
      params: { task: TaskId; question: EntryId; text: string };
    }
  /** Whether Ovra takes the recommendation of a question nobody answered in 30 minutes. */
  | { method: "board.take_recommended" }
  | { method: "board.set_take_recommended"; params: { on: boolean } };

export type BoardResponse =
  | {
      type: "board.entries";
      data: {
        entries: BoardEntry[];
        /** The index after the last entry: pass it as `since` next time. */
        next: number;
        /** Questions for the person that nobody answered yet. */
        open_for_person: EntryId[];
      };
    }
  | { type: "board.entry"; data: BoardEntry }
  | { type: "board.take_recommended"; data: { on: boolean } };

export type BoardEvent = {
  type: "board.changed";
  /** `open_for_person`: the questions for the person that wait after this entry, as in `board.entries`. */
  data: {
    project: ProjectId;
    task: TaskId;
    entry: BoardEntry;
    open_for_person: EntryId[];
  };
};

export type BoardResponseFor<M extends BoardRequest["method"]> = M extends "board.list"
  ? Extract<BoardResponse, { type: "board.entries" }>
  : M extends "board.take_recommended" | "board.set_take_recommended"
    ? Extract<BoardResponse, { type: "board.take_recommended" }>
    : Extract<BoardResponse, { type: "board.entry" }>;
