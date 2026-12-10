// Tasks the Coordinator archived when the person asked it to (`ARCHIVE T1`, owner 2026-12-10): the core
// stopped them; leaving the list is this window's, as for the person's own Archive. Each line is acted on
// once: the newest one acted on is kept per project, so a task opened again from Earlier tasks stays.

import type { CoordinatorEntry, ProjectId, SessionId } from "../lib/protocol";

const KEY = "ovra.coordinator.archived.";

/** The sessions the Coordinator archived after line `after`, and the newest such line; null when there are none. */
export function archivedSince(
  entries: readonly CoordinatorEntry[],
  after: number,
): { sessions: SessionId[]; last: number } | null {
  const lines = entries.filter((e) => e.kind === "closed" && e.archived && e.id > after);
  if (lines.length === 0) return null;
  const sessions = lines.flatMap((e) => (e.kind === "closed" ? e.sessions : []));
  return {
    sessions: [...new Set(sessions)],
    last: Math.max(...lines.map((e) => e.id)),
  };
}

/** The newest archive line of `project` already acted on; 0 for none. */
export function actedOn(project: ProjectId): number {
  try {
    return Number(localStorage.getItem(KEY + project)) || 0;
  } catch {
    return 0;
  }
}

export function markActed(project: ProjectId, id: number): void {
  try {
    localStorage.setItem(KEY + project, String(id));
  } catch {
    // Storage blocked: acted on again next time, which hides what is hidden already.
  }
}
