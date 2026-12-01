// Finished tasks leave the board on their own (docs/specs/task-history.md,
// "The archive"): a kept or discarded task goes to Earlier tasks once it has
// been finished for a while, and the oldest finished ones go when Finished
// holds more than the person wants. A stopped task is never taken for its
// age, as the person may resume it.
// Archiving hides and stops a task; nothing is deleted and Earlier tasks
// brings it back. Settings > Agents sets both rules.

import type { AgentSessions } from "../agents/sessions.svelte";
import type { SessionId } from "../lib/protocol";

const HOUR_MS = 3_600_000;

/** A finished card: when it last changed (ms since the Unix epoch; null when unknown), and whether its work was kept or discarded. */
export type Finished = { id: SessionId; at: number | null; decided: boolean };

export type Rules = {
  /** Hours a task stays finished on the board; 0 keeps it for any time. */
  afterHours: number;
  /** How many finished tasks the board keeps; 0 keeps them all. */
  keep: number;
};

/**
 * The finished tasks the rules take off the board: the kept or discarded ones
 * finished longer than `afterHours`, then the oldest beyond `keep`. A task with no known time
 * counts as the oldest but is never taken for its age.
 */
export function due(finished: readonly Finished[], rules: Rules, now: number): SessionId[] {
  const out = new Set<SessionId>();
  if (rules.afterHours > 0)
    for (const f of finished) if (f.decided && f.at !== null && now - f.at >= rules.afterHours * HOUR_MS) out.add(f.id);
  if (rules.keep > 0) {
    const newest = finished.filter((f) => !out.has(f.id)).sort((a, b) => (b.at ?? 0) - (a.at ?? 0));
    for (const f of newest.slice(rules.keep)) out.add(f.id);
  }
  return [...out];
}

/** When task `id` last changed: its newest message, change of status or result, across its parts. */
export function finishedAt(sessions: AgentSessions, id: SessionId): number | null {
  let at: number | null = null;
  for (const part of [id, ...sessions.workers(id)]) {
    const info = sessions.byId.get(part);
    const times = [info?.active_ms, info?.status_since_ms, sessions.reviews.get(part)?.ready_ms];
    for (const t of times) if (typeof t === "number" && t > 0 && (at === null || t > at)) at = t;
  }
  return at;
}

/**
 * Whether the board knows enough of `id` to archive it: a direct session, or
 * one the tasks name. Before the tasks are read a worker could look like a
 * task of its own, and it goes only with its Coordinator.
 */
export function known(sessions: AgentSessions, id: SessionId): boolean {
  return sessions.byId.get(id)?.mode === "direct" || sessions.roles.has(id);
}
