// Whose changes the git panel shows: a file an agent working in the project's
// own folder changed (an open review item of a direct session) is that task's;
// the rest of the folder's changes are the person's.

import type { ProjectId, ReviewItem, SessionId } from "../lib/protocol";

/** Each changed file of the folder that a task working there changed, with that task's name. */
export function agentFiles(
  items: Iterable<ReviewItem>,
  project: ProjectId,
  name: (session: SessionId) => string,
): Map<string, string> {
  const files = new Map<string, string>();
  for (const item of items) {
    if (item.project !== project || item.mode !== "direct" || item.state !== "open") continue;
    for (const file of item.files) if (file.by !== "outside") files.set(file.path, name(item.session));
  }
  return files;
}

/** The changed files' list title: whose they are, said once. */
export function listTitle(paths: readonly string[], owners: ReadonlyMap<string, string>): string {
  const tasks = new Set(paths.flatMap((p) => owners.get(p) ?? []));
  const mine = paths.some((p) => !owners.has(p));
  if (tasks.size === 0) return "Yours, not committed";
  if (!mine && tasks.size === 1) return `${[...tasks][0]}, not committed`;
  return "Not committed";
}

/** The folder every path is in, when they share one; null otherwise. */
export function commonFolder(paths: readonly string[]): string | null {
  const folders = new Set(paths.map((p) => p.slice(0, Math.max(p.lastIndexOf("/"), 0))));
  const [only] = folders;
  return folders.size === 1 && only ? only : null;
}
