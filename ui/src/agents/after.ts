// A task that follows another one (docs/specs/task-after-task.md): the words
// its row and status say while that task is not kept, and which tasks can be
// followed.

import type { SessionRole } from "./sessions.svelte";

/** What a task that follows another says while that one holds it. */
export const AFTER_WORDS = {
  waits: "Starts after Keep",
  keep_first: "Keep the first task first",
  discarded: "The task it builds on was discarded",
} as const;

/**
 * Whether "Next task on top of this…" fits a session: one agent in its own copy (no part of a split task, no
 * attempt), whose changes wait for review, and that waits for no task of its own.
 */
export function canFollow(role: SessionRole | undefined, waitsForReview: boolean): boolean {
  return (
    role?.kind === "worker" &&
    role.coordinator === null &&
    role.attempt === null &&
    !role.after?.state &&
    waitsForReview
  );
}
