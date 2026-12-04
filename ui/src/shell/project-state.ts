// What another project has going on, for its glyph in the project menu: its
// agents asking for approval, else its changes ready for review, else its
// agents at work. Nothing for a quiet project. Read from that project's own
// `agents.list` and `review.list`, never from the window's stores, so the
// window's "Needs you" stays the open project's.

import { isBusy } from "../agents/status";
import type { GlyphKind } from "../kit/status";
import type { ReviewItem, SessionInfo } from "../lib/protocol";

export type ProjectState = { kind: GlyphKind; word: string };

/** The state of one project from its sessions and review items; `waits` tells an item that waits for the person. */
export function projectState(
  sessions: readonly Pick<SessionInfo, "status">[],
  reviews: readonly ReviewItem[],
  waits: (item: ReviewItem) => boolean,
): ProjectState | null {
  const asking = sessions.filter((s) => s.status.state === "waiting_for_approval").length;
  if (asking > 0) return { kind: "needs-you", word: asking > 1 ? `Needs you · ${asking}` : "Needs you" };
  if (reviews.some(waits)) return { kind: "ready", word: "Ready for review" };
  if (sessions.some((s) => isBusy(s.status))) return { kind: "working", word: "Working" };
  return null;
}
