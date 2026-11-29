// The five task states the person sees, one glyph and one word each, for every
// place that shows where a task is: the task list, Focus, Reviews and the
// phone. Words follow docs/glossary.md ("Words in the UI").

import type { AgentStatus } from "../lib/protocol";

export type StatusKind = "working" | "needs-you" | "ready" | "done" | "failed";

export const STATUS_WORD: Record<StatusKind, string> = {
  working: "Working",
  "needs-you": "Needs you",
  ready: "Ready",
  done: "Done",
  failed: "Failed",
};

/**
 * Where a task is, in the person's terms. `waitsForReview`: its changes wait
 * for Keep or Discard. A task that waits for a free slot or is being set up
 * counts as working (its glyph stands still, see `isStill`); one the person
 * stopped counts as done.
 */
export function statusKind(status: AgentStatus, waitsForReview = false): StatusKind {
  switch (status.state) {
    case "waiting_for_approval":
      return "needs-you";
    case "failed":
      return "failed";
    case "queued":
    case "preparing":
    case "starting":
    case "working":
      return "working";
    case "idle":
    case "stopped":
      return waitsForReview ? "ready" : "done";
  }
}

/** Whether a working glyph should stand still: the task has not begun. */
export function isStill(status: AgentStatus): boolean {
  return status.state === "queued";
}
