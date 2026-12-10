// Mirrors crates/core/src/protocol/update.rs.

/** Which builds Ovra takes. */
export type UpdateChannel = "stable" | "beta";

/** A newer build and its notes (Markdown). */
export type Release = { version: string; notes: string };

export type UpdateState = {
  /** Whether this build updates itself: only release builds do. */
  available: boolean;
  channel: UpdateChannel;
  /** The running version. */
  version: string;
  /** Looking for, or downloading, a newer build now. */
  busy?: boolean;
  /** A downloaded, verified build waiting for Restart to update. */
  ready?: Release;
  /** Restart to update was pressed while agents work: Ovra restarts once nothing runs. */
  waiting?: boolean;
  /** What this version brought, until the person saw it. */
  whats_new?: Release;
  /** When Ovra last finished looking (ms since the epoch). */
  checked_at_ms?: number;
  /** Why the last look failed. */
  problem?: string;
};

export type UpdateRequest =
  | { method: "update.get" }
  /** Looks for a newer build now, as the timer would. */
  | { method: "update.check" }
  | { method: "update.set_channel"; params: { channel: UpdateChannel } }
  /** Installs the build that is ready and starts Ovra again. */
  | { method: "update.restart" }
  /** The person saw What's new for this version. */
  | { method: "update.seen" };

export type UpdateResponse = { type: "update.state"; data: UpdateState };

export type UpdateEvent = { type: "update.changed"; data: UpdateState };
