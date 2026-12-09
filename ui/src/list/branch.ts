// Which of a task's agents hang under its row in the list (owner, 2026-12-08):
// all of them unless the person folded the task, then only the one open (the
// task's glyph and Needs you still say what waits). Those that wait come first; the finished ones fold into "N done".
// Agents in the task's own state say nothing its row does not (round 13, 1A): two or more of them fold into one
// quiet "+N agents ..." line, so only the agents that differ from their task stand out.

import type { Word } from "../kit/status";
import type { SessionId } from "../lib/protocol";

/** A part's words once it finished and needs nothing more: it folds away. */
const FINISHED: ReadonlySet<Word> = new Set(["kept", "discarded", "no-changes", "stopped"]);

/** States an agent may share with its task without a row of its own; one that asks or failed always has its row. */
const SHARED: ReadonlySet<Word> = new Set([
  "working",
  "background",
  "ready-for-review",
  "queued",
  "waits-for-plan",
  "tries-again",
]);

type Agent = { id: SessionId; name: string; word: Word };

export function branchOf<A extends Agent>(
  parts: readonly A[],
  all: boolean,
  waits: (id: SessionId) => boolean,
  /** The agent open in the centre: it stays in sight when the task is folded. */
  open: string | null = null,
  /** The task's own state: its agents in it are `alike`, unless only one is. */
  like: Word | null = null,
): { live: A[]; alike: A[]; done: A[] } {
  const shown = all ? parts : parts.filter((p) => p.id === open);
  const same = shown.filter((p) => like !== null && p.word === like && SHARED.has(p.word) && p.id !== open);
  const alike = same.length > 1 ? same : [];
  const rest = shown.filter((p) => !alike.includes(p));
  const first = rest.filter((p) => waits(p.id));
  const after = rest.filter((p) => !waits(p.id));
  return {
    live: [...first, ...after.filter((p) => !FINISHED.has(p.word))],
    alike,
    done: after.filter((p) => FINISHED.has(p.word)),
  };
}
