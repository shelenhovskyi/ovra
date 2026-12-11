// Whose folder the side's Files, Git and Terminal show (owner picked A, 2026-12-11,
// docs/specs/agent-folder.md): the folder where the agent the person looks at works, or the project's.
import type { DirEntry, FileDiff, SessionId, SessionInfo } from "../lib/protocol";

/**
 * The agent whose own folder Files, Git and Terminal show, or null for the project's. Only an agent in a
 * folder of its own counts (one in the project folder shows the project anyway): the one picked in the side,
 * else the task itself when it works in its own copy. `toProject` holds the tasks the person sent back to
 * the project.
 */
export function folderAgent(
  task: SessionInfo | null,
  agents: readonly SessionInfo[],
  picked: SessionId | null,
  toProject: ReadonlySet<SessionId>,
): SessionId | null {
  if (!task || toProject.has(task.id)) return null;
  const own = ownFolders(task, agents);
  if (picked && own.includes(picked)) return picked;
  return own.includes(task.id) ? task.id : null;
}

/** The task's agents that work in a folder of their own, the task first. */
export function ownFolders(task: SessionInfo, agents: readonly SessionInfo[]): SessionId[] {
  return [task, ...agents].filter((s) => s.mode === "isolated").map((s) => s.id);
}

/** One row of a folder's tree as shown: its path, depth and whether it is an open folder. */
export type TreeRow = {
  path: string;
  name: string;
  depth: number;
  dir: boolean;
  open: boolean;
  entry: DirEntry;
};

/** The rows of the listings read so far, folders first as the core sorts them, open folders' children under them. */
export function treeRows(listings: ReadonlyMap<string, readonly DirEntry[]>, open: ReadonlySet<string>): TreeRow[] {
  const rows: TreeRow[] = [];
  const walk = (dir: string, depth: number): void => {
    for (const entry of listings.get(dir) ?? []) {
      // A copy's `.git` is git's own note of where the repository is, as the project's tree leaves it out.
      if (entry.name === ".git") continue;
      const path = dir ? `${dir}/${entry.name}` : entry.name;
      const isDir = entry.kind === "dir";
      const isOpen = isDir && open.has(path);
      rows.push({
        path,
        name: entry.name,
        depth,
        dir: isDir,
        open: isOpen,
        entry,
      });
      if (isOpen) walk(path, depth + 1);
    }
  };
  walk("", 0);
  return rows;
}

/** A file's diff as unified patch text, for the patch view. */
export function patchText(diff: FileDiff): string {
  const from = diff.from ?? diff.path;
  const head = `--- a/${from}\n+++ b/${diff.path}\n`;
  if (diff.binary) return `Binary files a/${from} and b/${diff.path} differ\n`;
  return (
    head +
    diff.hunks
      .map(
        (h) =>
          `@@ -${h.old_start},${h.old_lines} +${h.new_start},${h.new_lines} @@${h.header ? ` ${h.header}` : ""}\n${h.lines.join("\n")}\n`,
      )
      .join("")
  );
}
