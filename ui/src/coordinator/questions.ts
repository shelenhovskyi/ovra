// The questions block on the Coordinator page (docs/specs/deferred-questions.md):
// the open questions for the person from the project's tasks, grouped by task,
// one row each with the answer that will be sent. Pure: the page passes the
// Needs you list and the answers the person picked.

import type { BoardEntry, Choices, SessionId, TaskId } from "../lib/protocol";
import { PICKED_SEPARATOR } from "../lib/protocol/board";
import type { AllowedHost } from "../lib/protocol/netproxy";
import type { Need } from "../needs/queue";
import { IN_BROWSER } from "../requests/changes";

/** One question as its row reads it. */
export type Row = {
  /** The need's key: stable while the question is open. */
  key: string;
  task: TaskId;
  entry: BoardEntry;
  text: string;
  choices: Choices;
  /** The option that will be sent: the person's pick, else the recommendation; null when only words answer it. */
  answer: number | null;
  /** A question that takes several options (`choices.multiple`): the ticked ones, else null. */
  ticks: number[] | null;
  /** The person's own words; when not blank they are sent in place of the option. */
  words: string;
};

export type Group = { lead: SessionId; rows: Row[] };

/**
 * The project's open questions, grouped by task in the list's order; `picked`
 * holds the person's picks by key, `words` what they typed, `ticked` the
 * options ticked on a question that takes several.
 */
export function groups(
  list: readonly Need[],
  picked: ReadonlyMap<string, number>,
  words: ReadonlyMap<string, string> = new Map(),
  ticked: ReadonlyMap<string, readonly number[]> = new Map(),
): Group[] {
  const out: Group[] = [];
  for (const need of list) {
    if (need.what !== "question" || need.task === null || need.entry.body.kind !== "question") continue;
    const { text, to: _, kind: __, ...asked } = need.entry.body;
    // A step for the person (`done`, with `fallback`) is picked as options are: Done, Do it for me.
    const steps = asked.done ? [asked.done, ...(asked.fallback ? [asked.fallback] : [])] : [];
    const choices = asked.options?.length || steps.length === 0 ? asked : { ...asked, options: steps };
    const options = choices.options ?? [];
    const pick = picked.get(need.key);
    const answer = pick !== undefined && pick < options.length ? pick : (choices.recommended ?? null);
    const typed = words.get(need.key) ?? "";
    const several = choices.multiple && options.length > 0;
    const ticks = several
      ? [...(ticked.get(need.key) ?? (choices.recommended == null ? [] : [choices.recommended]))]
          .filter((i) => i < options.length)
          .sort((a, b) => a - b)
      : null;
    const row: Row = { key: need.key, task: need.task, entry: need.entry, text, choices, answer, ticks, words: typed };
    const group = out.find((g) => g.lead === need.lead);
    if (group) group.rows.push(row);
    else out.push({ lead: need.lead, rows: [row] });
  }
  return out;
}

/** The option(s) a row sends when no words are typed: the ticked ones joined, else the one picked; undefined when none. */
export function picks(row: Row): string | undefined {
  const options = row.choices.options ?? [];
  if (row.ticks) return row.ticks.length ? row.ticks.map((i) => options[i]).join(PICKED_SEPARATOR) : undefined;
  return row.answer === null ? undefined : options[row.answer];
}

/** The answers Send posts: every row with words or an option to send, as its text. */
export function toSend(all: readonly Group[]): { key: string; task: TaskId; question: string; text: string }[] {
  return all.flatMap((g) =>
    g.rows.flatMap((row) => {
      const text = row.words.trim() || picks(row);
      return text === undefined ? [] : [{ key: row.key, task: row.task, question: row.entry.id, text }];
    }),
  );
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
      if (entry.author.kind !== "ovra" || entry.body.kind !== "answer") continue;
      const key = `decided:${task}:${entry.id}`;
      if (seen.has(key) || now - (entry.at_ms ?? 0) > DECIDED_FOR_MS) continue;
      const asked = entry.body.question;
      const question = entries.find((e) => e.id === asked);
      // Only a pick among options is Ovra deciding for the person: a settings
      // request it answered itself (sites at Bypass) has none.
      if (question?.body.kind !== "question" || !question.body.options?.length) continue;
      const changed = entries.some(
        (e) =>
          e.author.kind === "person" &&
          e.body.kind === "note" &&
          e.body.text.startsWith(`Changed my answer to ${asked} `),
      );
      if (changed) continue;
      const { text, to: _, kind: __, ...choices } = question.body;
      out.push({ key, lead, task, question, text, choices, taken: choices.recommended ?? 0, at: entry.at_ms ?? 0 });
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
