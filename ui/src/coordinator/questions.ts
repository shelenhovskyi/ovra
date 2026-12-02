// The questions block on the Coordinator page (docs/specs/deferred-questions.md):
// the open questions for the person from the project's tasks, grouped by task,
// one row each with the answer that will be sent. Pure: the page passes the
// Needs you list and the answers the person picked.

import type { BoardEntry, Choices, SessionId, TaskId } from "../lib/protocol";
import type { Need } from "../needs/queue";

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
};

export type Group = { lead: SessionId; rows: Row[] };

/** The project's open questions, grouped by task in the list's order; `picked` holds the person's picks by key. */
export function groups(list: readonly Need[], picked: ReadonlyMap<string, number>): Group[] {
  const out: Group[] = [];
  for (const need of list) {
    if (need.what !== "question" || need.task === null || need.entry.body.kind !== "question") continue;
    const { text, to: _, kind: __, ...choices } = need.entry.body;
    const options = choices.options ?? [];
    const pick = picked.get(need.key);
    const answer = pick !== undefined && pick < options.length ? pick : (choices.recommended ?? null);
    const row: Row = { key: need.key, task: need.task, entry: need.entry, text, choices, answer };
    const group = out.find((g) => g.lead === need.lead);
    if (group) group.rows.push(row);
    else out.push({ lead: need.lead, rows: [row] });
  }
  return out;
}

/** The answers Send posts: every row with an option to send, as its text. */
export function toSend(all: readonly Group[]): { task: TaskId; question: string; text: string }[] {
  return all.flatMap((g) =>
    g.rows.flatMap((row) => {
      const text = row.answer === null ? undefined : row.choices.options?.[row.answer];
      return text === undefined ? [] : [{ task: row.task, question: row.entry.id, text }];
    }),
  );
}
