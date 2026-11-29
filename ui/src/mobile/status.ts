// The five states every task shows, with one word each. Stands in for the
// shared kit's `kit/status.ts` until it lands on main; same names and API.

import type { AgentStatus } from "../lib/protocol";

export type StatusKind = "working" | "needs-you" | "ready" | "done" | "failed";

export const STATUS_WORD: Record<StatusKind, string> = {
  working: "Working",
  "needs-you": "Needs you",
  ready: "Ready",
  done: "Done",
  failed: "Failed",
};

export function statusKind(status: AgentStatus, waitsForReview: boolean): StatusKind {
  switch (status.state) {
    case "waiting_for_approval":
      return "needs-you";
    case "queued":
    case "preparing":
    case "starting":
    case "working":
      return "working";
    case "failed":
      return "failed";
    case "idle":
    case "stopped":
      return waitsForReview ? "ready" : "done";
  }
}
