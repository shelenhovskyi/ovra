// What the "While you were away" line (away.svelte.ts) reads of a project's
// agents in Tasks: the sessions that ended, with their words, and the ones
// whose changes wait for review. Words come from the agents' own status
// labels, so the line and the task list say the same thing.

import { isBusy } from "../agents/status";
import type { AgentStatus, ProjectId, SessionId, SessionInfo } from "../lib/protocol";

/** What the model reads of a project's sessions; `AgentSessions` is one. */
export interface FocusSource {
  /** The project's sessions the person has not closed. */
  shown(project: ProjectId): SessionInfo[];
  name(id: SessionId): string;
  /** What the session does now, in words. */
  status(id: SessionId): string;
  waitsForReview(id: SessionId): boolean;
  workers(coordinator: SessionId): SessionId[];
  readonly byId: ReadonlyMap<SessionId, SessionInfo>;
  readonly roles: ReadonlyMap<SessionId, { kind: string }>;
}

export type FocusRow = { id: SessionId; name: string; status: string };

/** The ended sessions and the ones whose changes wait for review, oldest first. */
export function focusSections(sessions: FocusSource, project: ProjectId): { done: FocusRow[]; reviews: SessionId[] } {
  const out = { done: [] as FocusRow[], reviews: [] as SessionId[] };
  for (const info of sessions.shown(project)) {
    const waits = sessions.waitsForReview(info.id);
    if (waits) out.reviews.push(info.id);
    if (!ended(sessions, info.id, info.status)) continue;
    // Finished, but its changes are not kept yet: it still waits for the person.
    const status = waits ? "Waiting for review" : sessions.status(info.id);
    out.done.push({ id: info.id, name: sessions.name(info.id), status });
  }
  return out;
}

function ended(sessions: FocusSource, id: SessionId, status: AgentStatus): boolean {
  if (status.state === "queued" || status.state === "preparing" || isBusy(status)) return false;
  // A task's coordinator that waits for its workers is still on it.
  if (sessions.roles.get(id)?.kind === "coordinator") {
    const workers = sessions.workers(id).map((w) => sessions.byId.get(w)?.status ?? null);
    if (workers.some((s) => isBusy(s) || s?.state === "queued" || s?.state === "preparing")) return false;
  }
  return true;
}
