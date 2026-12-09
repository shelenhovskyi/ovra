// A task's outcome in three lines (done, checked, left), read from the
// agent's last message or its review summary. Ovra asks agents to end with
// these lines (`agents/roles/task.md`, `worker.md`); text without them has
// no summary, and the UI shows the agent's own words as before.

import type { AgentMessage } from "../lib/protocol";
import { reportOf } from "./report";

/** What the agent says it did, how it checked it and what is left; a line it left out is null. */
export type TaskSummary = { done: string; checked: string | null; left: string | null };

const LABELS: [keyof TaskSummary, RegExp][] = [
  ["done", /^(done|changed|did)$/],
  ["checked", /^(checked|verified|tested)$/],
  ["left", /^(left|remaining|not done|left to do|todo|to do|next)$/],
];

/** One `Label: text` line, once list marks, headings and bold are taken off. */
const LINE = /^([A-Za-z][A-Za-z ]{1,14}?)\s*:\s*(.*)$/;

/** The summary in `text`: the last `Done:` line and the `Checked:` and `Left:` lines after it. */
export function taskSummary(text: string | null | undefined, max = MAX_LINE): TaskSummary | null {
  if (!text) return null;
  const lines = text.split("\n");
  let found: TaskSummary | null = null;
  for (const line of lines) {
    const m = LINE.exec(
      line
        .trim()
        .replace(/^([-*+]|#+)\s+/, "")
        .replace(/\*\*|__/g, ""),
    );
    if (!m) continue;
    const label = (m[1] ?? "").trim().toLowerCase();
    const key = LABELS.find(([, re]) => re.test(label))?.[0];
    const raw = m[2] ?? "";
    if (!key || !raw.trim()) continue;
    const value = key === "left" ? (forPerson(raw, max) ?? "Nothing") : clean(raw, max);
    // A later Done line starts a new summary: the last one is the answer.
    if (key === "done") found = { done: value, checked: null, left: null };
    else if (found) found[key] = value;
  }
  return found;
}

/** How long a line may get: whole sentences up to this many characters. */
const MAX_LINE = 240;

/** Sentences of agent prose: a stop, then a space and a capital (in any script), a backtick or a digit. */
const SENTENCE = /(?<=[.!?])\s+(?=[\p{Lu}`\d])/u;

/**
 * The line as whole sentences that fit `max`; only a first sentence
 * longer than that is cut, at a word.
 */
export function clean(value: string, max = MAX_LINE): string {
  const plain = value.trim().replace(/\s+/g, " ");
  const sentences = plain.split(SENTENCE);
  let out = sentences[0] ?? "";
  for (const next of sentences.slice(1)) {
    if (out.length + 1 + next.length > max) break;
    out += ` ${next}`;
  }
  if (out.length > max) {
    const cut = out.slice(0, max - 1);
    const space = cut.lastIndexOf(" ");
    out = `${(space > max / 2 ? cut.slice(0, space) : cut).trimEnd()}…`;
  }
  return out;
}

/**
 * Sentences of "Left" that are Ovra's job, not the person's: committing and
 * pushing (Keep does that), files sitting untracked in the agent's copy.
 */
const OVRAS_JOB =
  /\b(commit(s|ted|ting)?|push(es|ed|ing)?|untracked|worktree|staged|unstaged|not (yet )?(committed|pushed))\b/i;

/** What is left for the person, without what Ovra does anyway, as `clean` cuts it; null when nothing is. */
function forPerson(left: string, max = MAX_LINE): string | null {
  const kept = left
    .trim()
    .split(SENTENCE)
    .filter((s) => !OVRAS_JOB.test(s));
  return kept.length > 0 ? clean(kept.join(" "), max) : null;
}

/** Whether what is left reads as nothing, so the line can say so calmly. */
export function nothingLeft(left: string | null): boolean {
  return left !== null && /^(nothing|none|no|n\/a|-)\.?$/i.test(left.trim());
}

/** A session's summary: from its review's summary, else from its last answer. */
export function sessionSummary(
  review: { summary: string | null } | undefined,
  messages: readonly AgentMessage[] | undefined,
  max = MAX_LINE,
): TaskSummary | null {
  return taskSummary(review?.summary, max) ?? taskSummary(reportOf(messages), max);
}
