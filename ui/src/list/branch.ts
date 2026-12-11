// Which of a task's agents hang under its row in the list (owner, 2026-12-08):
// all of them unless the person folded the task, then only the one open (the
// task's glyph and Needs you still say what waits). Those that wait come first; the finished ones fold into "N done".
// Each agent has its own row with its name (owner, 2026-12-10: "2 agents working" said less than the names did).
// Only a very large team folds the agents in their task's own state into one quiet "+N agents ..." line
// (round 13, 1A), so a long branch does not push the other tasks out of sight.

import { WORD, type Word } from "../kit/status";
import type { ProjectId, SessionId } from "../lib/protocol";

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

/** How many agents in their task's own state it takes to fold them into one line. */
export const FOLD_ALIKE_FROM = 8;

export function branchOf<A extends Agent>(
  parts: readonly A[],
  all: boolean,
  waits: (id: SessionId) => boolean,
  /** The agent open in the centre: it stays in sight when the task is folded. */
  open: string | null = null,
  /** The task's own state: its agents in it are `alike`, once there are `FOLD_ALIKE_FROM` of them. */
  like: Word | null = null,
): { live: A[]; alike: A[]; done: A[] } {
  const shown = all ? parts : parts.filter((p) => p.id === open);
  const same = shown.filter((p) => like !== null && p.word === like && SHARED.has(p.word) && p.id !== open);
  const alike = same.length >= FOLD_ALIKE_FROM ? same : [];
  const rest = shown.filter((p) => !alike.includes(p));
  const first = rest.filter((p) => waits(p.id));
  const after = rest.filter((p) => !waits(p.id));
  return {
    live: [...first, ...after.filter((p) => !FINISHED.has(p.word))],
    alike,
    done: after.filter((p) => FINISHED.has(p.word)),
  };
}

/**
 * An agent as the branch draws it; `why` says why a queued one has not started, `elsewhere` the
 * project a task started for this one runs in (`groups.ts` `underServed`).
 */
export type AgentPart = Agent & { why?: string; elsewhere?: ProjectId };

/** A branch row's tooltip: name and state; a queued agent adds that it has not started and why. */
export function agentTitle(part: AgentPart): string {
  if (part.word !== "queued") return `${part.name} · ${WORD[part.word]}`;
  return `${part.name} · Queued, not started yet${part.why ? `. ${part.why}` : ""}`;
}
