// What the person has read of each task's review, and where they were:
// "Mark as read" per file, and the file and diff scroll last seen, so
// coming back to a task's Review tab shows the same file at the same place
// (docs/specs/redesign-board.md, R1; ROUND-3 rule 3). Kept in this window
// only (the core keeps none yet, plan item L5).
//
// A mark holds the file's size of change when it was read: when the agent
// changes the file again, the mark no longer counts. A file that only moved
// needs no mark.

import { SvelteMap } from "svelte/reactivity";
import type { FileChange, SessionId } from "../lib/protocol";
import { onlyMoved, type ReviewFile } from "./model";

/** Where the person was in a task's review: a file (by `ReviewFile.key`), or the summary. */
export type Seen = { file: string | null; scroll: number };

function stamp(file: FileChange): string {
  return `${file.kind}:${file.additions}:${file.deletions}:${file.from ?? ""}`;
}

/** The files of a review as they are now: a new file, or a file the agent changed again, makes another. */
function signature(files: readonly ReviewFile[]): string {
  return files.map((f) => `${f.key}=${stamp(f.file)}`).join("\n");
}

export class ReviewReads {
  /** By task, by file key: the file's stamp when it was marked read. */
  private readonly marks = new SvelteMap<SessionId, Map<string, string>>();
  private readonly seen = new SvelteMap<SessionId, Seen>();
  /** By task: the files' signature when the changes were last on screen. */
  private readonly onScreen = new SvelteMap<SessionId, string>();

  /** The changes of `task` were on screen as `files` are now. */
  sawChanges(task: SessionId, files: readonly ReviewFile[]): void {
    const now = signature(files);
    if (this.onScreen.get(task) !== now) this.onScreen.set(task, now);
  }

  /** Whether `task`'s changes, as they are now, were on screen; a review without files has nothing to show. */
  wereShown(task: SessionId, files: readonly ReviewFile[]): boolean {
    return files.length === 0 || this.onScreen.get(task) === signature(files);
  }

  /** The keys of `task`'s files that are read, as they are now; a file that only moved always is. */
  readIn(task: SessionId, files: readonly ReviewFile[]): Set<string> {
    const marks = this.marks.get(task);
    return new Set(files.filter((f) => onlyMoved(f.file) || marks?.get(f.key) === stamp(f.file)).map((f) => f.key));
  }

  /** Marks `file` of `task` read, or not read. */
  mark(task: SessionId, file: ReviewFile, read: boolean): void {
    const marks = new Map(this.marks.get(task));
    if (read) marks.set(file.key, stamp(file.file));
    else marks.delete(file.key);
    this.marks.set(task, marks);
  }

  /** Where the person was in `task`'s review: the summary at the top until they went elsewhere. */
  place(task: SessionId): Seen {
    return this.seen.get(task) ?? { file: null, scroll: 0 };
  }

  /** Remembers the file shown; a new file starts at its top. */
  show(task: SessionId, file: string | null): void {
    if (this.place(task).file === file) return;
    this.seen.set(task, { file, scroll: 0 });
  }

  /** Remembers how far the shown file or summary is scrolled. */
  scrolled(task: SessionId, scroll: number): void {
    const at = this.place(task);
    if (at.scroll !== scroll) this.seen.set(task, { ...at, scroll });
  }
}

let shared: ReviewReads | null = null;

/** The window's one record of what was read; the task sheet and Next share it. */
export function reviewReads(): ReviewReads {
  shared ??= new ReviewReads();
  return shared;
}
