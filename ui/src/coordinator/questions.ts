// The questions block on the Coordinator page (docs/specs/deferred-questions.md):
// the open questions for the person from the project's tasks, grouped by task.
// Pure: the page passes the Needs you list.

import type { BoardEntry, Choices, SessionId, TaskId } from "../lib/protocol";
import type { AllowedHost } from "../lib/protocol/netproxy";
import type { Need } from "../needs/queue";
import { IN_BROWSER } from "../requests/changes";

/** One question as its card reads it. */
export type Row = {
  /** The need's key: stable while the question is open. */
  key: string;
  task: TaskId;
  entry: BoardEntry;
  text: string;
  choices: Choices;
  /** When it was asked, ms since the Unix epoch; null when not known. */
  since: number | null;
  /**
   * Why it asks, in the report's words it came from (`Choices.context`), drawn above it; null when the row above
   * in its task drew the same words already, or it has none.
   */
  why: string | null;
};

export type Group = { lead: SessionId; rows: Row[] };

/** The project's open questions, grouped by task in the list's order. */
export function groups(list: readonly Need[]): Group[] {
  const out: Group[] = [];
  for (const need of list) {
    if (need.what !== "question" || need.task === null || need.entry.body.kind !== "question") continue;
    const { text, to: _, kind: __, ...asked } = need.entry.body;
    // A step for the person (`done`, with `fallback`) is picked as options are: Done, Do it for me.
    const steps = asked.done ? [asked.done, ...(asked.fallback ? [asked.fallback] : [])] : [];
    const choices = asked.options?.length || steps.length === 0 ? asked : { ...asked, options: steps };
    const group = out.find((g) => g.lead === need.lead);
    // One report's questions carry the same words: they read once, above the first of them.
    const above = group?.rows.at(-1)?.choices.context;
    const why = asked.context && asked.context !== above ? asked.context : null;
    const row: Row = {
      key: need.key,
      task: need.task,
      entry: need.entry,
      text,
      choices,
      since: need.since,
      why,
    };
    if (group) group.rows.push(row);
    else out.push({ lead: need.lead, rows: [row] });
  }
  return out;
}

/** A question Ovra answered with its recommendation (the 30-minute rule), as its row reads it. */
export type Decided = {
  key: string;
  lead: SessionId;
  task: TaskId;
  question: BoardEntry;
  text: string;
  choices: Choices;
  taken: number;
  /** When Ovra answered, ms since the Unix epoch: its line stands where that was in the conversation. */
  at: number;
};

/** How long a decision or an answer stays listed. */
const DECIDED_FOR_MS = 24 * 60 * 60_000;

/** The person's note that changes an answer Ovra took; its start names the question. */
export function changeNote(question: BoardEntry, option: string): string {
  const text = question.body.kind === "question" ? question.body.text : "";
  return `Changed my answer to ${question.id} ("${text}"): ${option}`;
}

/**
 * Questions of `tasks` (task to lead) that Ovra answered in the last day and the
 * person has not changed, oldest first; `seen` holds the keys the person put away.
 */
export function decided(
  boards: ReadonlyMap<TaskId, readonly BoardEntry[]>,
  tasks: ReadonlyMap<TaskId, SessionId>,
  seen: ReadonlySet<string>,
  now: number,
): Decided[] {
  const out: Decided[] = [];
  for (const [task, lead] of tasks) {
    const entries = boards.get(task) ?? [];
    for (const entry of entries) {
      // Only an answer Ovra gave in the person's place after the wait: never one that closes a question the
      // person answered in their words, a withdrawn one, or one the rules settled (its own line says so).
      if (entry.body.kind !== "answer" || entry.body.taken !== "waited") continue;
      const key = `decided:${task}:${entry.id}`;
      if (seen.has(key) || now - (entry.at_ms ?? 0) > DECIDED_FOR_MS) continue;
      const asked = entry.body.question;
      const question = entries.find((e) => e.id === asked);
      if (question?.body.kind !== "question" || !question.body.options?.length) continue;
      const changed = entries.some(
        (e) =>
          e.author.kind === "person" &&
          e.body.kind === "note" &&
          e.body.text.startsWith(`Changed my answer to ${asked} `),
      );
      if (changed) continue;
      const { text, to: _, kind: __, ...choices } = question.body;
      out.push({
        key,
        lead,
        task,
        question,
        text,
        choices,
        taken: choices.recommended ?? 0,
        at: entry.at_ms ?? 0,
      });
    }
  }
  return out;
}

/** An answer the person gave a question of a task, as its trace line reads it ("You answered: …"). */
export type Answered = {
  key: string;
  lead: SessionId;
  task: TaskId;
  question: BoardEntry;
  /** What was sent: an option, the person's words, or "Applied: …". */
  answer: string;
  options: string[];
  /** The sites an Apply allowed, when sites were all it changed: Undo takes them out again. */
  sites: AllowedHost[] | null;
  /** When the person answered, ms since the Unix epoch. */
  at: number;
};

/** The longest question an answered line shows: the task holds the rest. */
const ASKED_MAX = 120;

/**
 * A question as its answered line names it: its short title when the agent gave one, else its text on
 * one line, cut with an ellipsis. Never the agent's whole report (owner, 2026-12-09: long grey blocks).
 */
export function askedLine(question: BoardEntry): string {
  if (question.body.kind !== "question") return "";
  const title = question.body.title?.trim();
  if (title) return title;
  const line = question.body.text.replace(/\s+/g, " ").trim();
  return line.length > ASKED_MAX ? `${line.slice(0, ASKED_MAX - 1).trimEnd()}…` : line;
}

/** The person's note that takes back the sites an Apply allowed; its start names the question. */
export function undoNote(question: BoardEntry, sites: readonly AllowedHost[]): string {
  const names = sites.map((s) => (s.port === undefined ? s.host : `${s.host}:${s.port}`)).join(", ");
  return `Undid my answer to ${question.id}: ${names} no longer allowed.`;
}

/**
 * The questions of `tasks` (task to lead) the person answered in the last day and has not changed
 * or undone since, oldest first; `seen` holds the keys the person put away.
 */
export function answeredByYou(
  boards: ReadonlyMap<TaskId, readonly BoardEntry[]>,
  tasks: ReadonlyMap<TaskId, SessionId>,
  seen: ReadonlySet<string>,
  now: number,
): Answered[] {
  const out: Answered[] = [];
  for (const [task, lead] of tasks) {
    const entries = boards.get(task) ?? [];
    for (const entry of entries) {
      if (entry.author.kind !== "person" || entry.body.kind !== "answer") continue;
      const key = `answered:${task}:${entry.id}`;
      if (seen.has(key) || now - (entry.at_ms ?? 0) > DECIDED_FOR_MS) continue;
      const asked = entry.body.question;
      const question = entries.find((e) => e.id === asked);
      if (question?.body.kind !== "question") continue;
      const later = entries.some(
        (e) =>
          e.author.kind === "person" &&
          e.body.kind === "note" &&
          (e.body.text.startsWith(`Changed my answer to ${asked} `) ||
            e.body.text.startsWith(`Undid my answer to ${asked}:`)),
      );
      if (later) continue;
      const settings = question.body.settings ?? [];
      // A site for the task's browser alone ends with the task: only the project's list has an Undo.
      const applied = entry.body.text.startsWith("Applied:") && !entry.body.text.includes(IN_BROWSER);
      const sites =
        applied && settings.length > 0 && settings.every((c) => c.key === "site")
          ? settings.flatMap((c) => (c.key === "site" ? [c.site] : []))
          : null;
      out.push({
        key,
        lead,
        task,
        question,
        answer: entry.body.text,
        options: question.body.options ?? [],
        sites,
        at: entry.at_ms ?? 0,
      });
    }
  }
  return out;
}
