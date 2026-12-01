// What a task's Code tab lists (docs/specs/redesign-board.md, K2): the
// task's changed files per repository, read-only.

import type { FileChange, ProjectId, ReviewItem } from "../lib/protocol";

/** One repository of the task, with its changed files in path order. */
export type ChangedRepo = { item: ReviewItem; project: ProjectId; files: FileChange[] };

/** The task's repositories as `items` lists them (`taskItems` gives one per repository, main first), files by path. */
export function changedRepos(items: readonly ReviewItem[]): ChangedRepo[] {
  return items.map((item) => ({
    item,
    project: item.project,
    files: [...item.files].sort((a, b) => a.path.localeCompare(b.path)),
  }));
}

/** The file to show: `wanted` while it is still changed, else the first. */
export function shownFile(repo: ChangedRepo | undefined, wanted: string | null): FileChange | null {
  if (!repo) return null;
  return repo.files.find((file) => file.path === wanted) ?? repo.files[0] ?? null;
}

/** What a changed file's row says after its name. */
export function changeWord(file: FileChange): string {
  switch (file.kind) {
    case "added":
      return "New";
    case "deleted":
      return "Deleted";
    case "renamed":
      return "Renamed";
    default:
      return `+${file.additions} −${file.deletions}`;
  }
}

/** A changed file's name, the last part of its path. */
export function baseName(path: string): string {
  return path.slice(path.lastIndexOf("/") + 1);
}
