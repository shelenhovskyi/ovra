// Which waiting review of an agent In this folder changed a file, for the
// editor's Keep and Undo per part (agent-parts.ts).

import type { ProjectId, ReviewItem } from "../lib/protocol";

/**
 * The review in `project` whose direct agent alone changed `path` and that
 * still waits for the person, with the path; null if there is none. Files
 * the person or another tool changed too are decided in Reviews.
 */
export function agentFile(
  items: readonly ReviewItem[],
  project: ProjectId,
  path: string,
): { id: string; path: string } | null {
  for (const item of items) {
    if (item.project !== project || item.mode !== "direct") continue;
    if (item.state !== "open" && item.state !== "partly_approved") continue;
    const file = item.files.find((f) => f.path === path);
    if (file && file.by === "agent" && (file.kind === "modified" || file.kind === "added") && !file.blocked)
      return { id: item.id, path };
  }
  return null;
}
