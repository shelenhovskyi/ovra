// Words for agent states. Every state has a text label, so state is never
// shown by colour alone.

import { worksInBackground } from "../kit/status";
import type { AgentStatus, SessionInfo } from "../lib/protocol";

export function statusLabel(status: AgentStatus): string {
  switch (status.state) {
    case "queued":
      return "Waiting its turn";
    case "preparing":
      return "Preparing a copy";
    case "starting":
      return "Starting";
    case "working":
      return "Working";
    case "waiting_for_approval":
      return "Needs you";
    case "idle":
      // The turn ended and nothing waits for an answer: done, until the person
      // asks for more. A turn that ended with an error says so instead
      // (`failedLabel`).
      return "Done";
    case "stopped":
      return "Stopped";
    case "failed":
      return `Failed: ${status.message}`;
  }
}

/** Whether the session can no longer take messages. */
export function isEnded(status: AgentStatus): boolean {
  return status.state === "stopped" || status.state === "failed";
}

/**
 * Whether the session may still change its files: anything but idle or
 * ended, queued too. Its changes wait for no decision until then: the core
 * refuses Keep while it works (`review.approve`). Work it left running in the
 * background counts: the agent goes on once it ends.
 */
export function stillWorks(info: Pick<SessionInfo, "status" | "background"> | null | undefined): boolean {
  if (!info) return false;
  return atWork(info.status) || (!isEnded(info.status) && worksInBackground(info));
}

/** [`stillWorks`] by its state alone: a turn runs or waits to. */
function atWork(status: AgentStatus | null | undefined): boolean {
  return !!status && status.state !== "idle" && !isEnded(status);
}

/** Whether the session is being prepared, starting or in a turn. */
export function isBusy(status: AgentStatus | null): boolean {
  return (
    status?.state === "preparing" ||
    status?.state === "starting" ||
    status?.state === "working" ||
    status?.state === "waiting_for_approval"
  );
}
