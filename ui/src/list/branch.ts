// Which of a task's agents hang under its row in the list (owner, 2026-12-08):
// all of them unless the person folded the task, then only the ones that wait
// for the person and the one open. Those that wait come first; the finished ones fold into "N done".

import type { Word } from "../kit/status";
import type { SessionId } from "../lib/protocol";

/** A part's words once it finished and needs nothing more: it folds away. */
const FINISHED: ReadonlySet<Word> = new Set(["kept", "discarded", "no-changes", "stopped"]);

type Agent = { id: SessionId; name: string; word: Word };

export function branchOf<A extends Agent>(
  parts: readonly A[],
  all: boolean,
  waits: (id: SessionId) => boolean,
  /** The agent open in the centre: it stays in sight when the task is folded. */
  open: string | null = null,
): { live: A[]; done: A[] } {
  const shown = all ? parts : parts.filter((p) => waits(p.id) || p.id === open);
  const first = shown.filter((p) => waits(p.id));
  const rest = shown.filter((p) => !waits(p.id));
  return {
    live: [...first, ...rest.filter((p) => !FINISHED.has(p.word))],
    done: rest.filter((p) => FINISHED.has(p.word)),
  };
}
