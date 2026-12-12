// What was answered for the person, in one block (docs/specs/chat-style-a.md,
// 2): the Coordinator from their words, a rule of the project's, or Ovra
// after 30 minutes without an answer. Each row says the question, the answer
// and why, with Change; rows that come together stand in one block.
import type { BoardEntry, CoordinatorEntry, SessionId, TaskId } from "../lib/protocol";

export type ForYouRow =
  /** Ovra took the recommended option after 30 minutes: Change picks another on the task's board. */
  | {
      why: "waited";
      key: string;
      task: TaskId;
      title: string;
      question: BoardEntry;
      text: string;
      options: string[];
      taken: number;
    }
  /** The Coordinator answered by a rule of the project's, `rule` as written there. */
  | { why: "rule"; key: string; session: SessionId; title: string; text: string; answer: string; rule: string }
  /** The Coordinator sent the person's own words as the answer. */
  | { why: "words"; key: string; session: SessionId; title: string; text: string; answer: string };

/** Why a row was answered, in the person's terms. */
export function reasonOf(row: ForYouRow): string {
  if (row.why === "waited") return "after 30 min";
  if (row.why === "rule") return `your rule: “${row.rule}”`;
  return "your words";
}

/**
 * The Coordinator's answered and rule-decided lines that follow each other, by the first one's id, and the
 * ids of those that join an earlier one: one block for a run, not a line each.
 */
export function forYouRuns(entries: readonly CoordinatorEntry[]): { runs: Map<number, number[]>; joined: Set<number> } {
  const runs = new Map<number, number[]>();
  const joined = new Set<number>();
  let run: number[] | null = null;
  for (const e of entries) {
    if (e.kind !== "answered" && e.kind !== "decided") {
      run = null;
      continue;
    }
    if (run) {
      run.push(e.id);
      joined.add(e.id);
    } else {
      run = [e.id];
      runs.set(e.id, run);
    }
  }
  return { runs, joined };
}

/** The rows a run's lines give, in order; `title` names a session's task. */
export function rowsOfRun(entries: readonly CoordinatorEntry[], title: (session: SessionId) => string): ForYouRow[] {
  return entries.flatMap((e): ForYouRow[] => {
    if (e.kind === "decided")
      return [
        {
          why: "rule",
          key: `rule-${e.id}`,
          session: e.session,
          title: title(e.session),
          text: e.question,
          answer: e.answer,
          rule: e.rule,
        },
      ];
    if (e.kind === "answered")
      return (e.answers ?? []).map((a, i) => ({
        why: "words",
        key: `words-${e.id}-${i}`,
        session: a.session,
        title: title(a.session),
        text: a.question,
        answer: a.answer,
      }));
    return [];
  });
}
