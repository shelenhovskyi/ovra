// The task sheet's footer (docs/specs/redesign-board.md, T4a): everything the
// person must act on sits there, one box at a time. This picks the box for a
// task's state; the boxes are drawn by Footer.svelte. After an answer the
// same place holds a result line (ROUND-3 rule 1): nothing that can be
// pressed lands where a decision button was.

import type { AgentStatus } from "../lib/protocol";
import type { BoardEntry } from "../lib/protocol/board";
import type { PermissionRequest } from "../lib/protocol/permissions";
import type { ReviewItem } from "../lib/protocol/review";

/** What the footer reads about the open task. */
export type FooterState = {
  status: AgentStatus;
  /** The ended session can go on with a message. */
  resumable: boolean;
  /** Ovra's quit cut its turn off. */
  interrupted: boolean;
  /** The first request of the open session that waits for the person. */
  approval: PermissionRequest | null;
  /** Parts whose requests wait: they are answered on the side's Parts tab (docs/specs/several-projects.md, S3). */
  partsAsk: string[];
  /** The first question on the task's board that waits for the person. */
  question: BoardEntry | null;
  /** Every question on the task's board that waits for the person, the first one first. */
  questions?: BoardEntry[];
  /** Why the task cannot go on: its account is signed out. */
  signedOut: string | null;
  /** A part's copy could not be prepared. */
  setupFailed: boolean;
  /** The task planned first and waits for its plan to be approved. */
  planReady: boolean;
  /** A review of the open session that waits for Keep or Discard. */
  decision: ReviewItem | null;
  /** Parts whose reviews wait: they are decided in each part's own sheet. */
  partsReview: ReviewItem[];
  /** The last turn ended in an error that Retry can ask again. */
  turnFailed: boolean;
  /** When Ovra continues the task by itself: its plan hit its usage limit; null when nothing waits. */
  planWait: number | null;
  /** That wait tries a turn that failed in passing again, not the plan's limit. */
  waitRetry?: boolean;
  /** A research answer waits to be saved or handed on. */
  report: boolean;
  /** What the person's last answer in the footer did, and when. */
  answered: { text: string; at: number } | null;
  /** The task moved on since that answer: a new message or another state. */
  moved: boolean;
  now: number;
};

export type FooterBox =
  | { kind: "result"; text: string }
  | { kind: "approval"; request: PermissionRequest }
  | { kind: "question"; entry: BoardEntry; entries: BoardEntry[] }
  | { kind: "parts-ask"; parts: string[] }
  | { kind: "signed-out"; message: string }
  | { kind: "setup-failed" }
  | { kind: "decision"; review: ReviewItem }
  | { kind: "parts-review"; reviews: ReviewItem[] }
  | { kind: "plan" }
  | { kind: "resume"; interrupted: boolean }
  | { kind: "ended" }
  | { kind: "research" }
  | { kind: "error" }
  | { kind: "plan-wait"; until: number; retry: boolean }
  | { kind: "composer" };

export type FooterKind = FooterBox["kind"];

/** A result line stays at least this long before the next thing that waits takes its place (ROUND-3 rule 1). */
export const RESULT_MS = 600;

/**
 * The boxes that keep the composer under them: the person can still write
 * to the agent (change the plan, ask about the answer, say what to try).
 */
export const WITH_COMPOSER: ReadonlySet<FooterKind> = new Set([
  // The person may talk to the agent before they decide (owner, 2026-12-04):
  // a request, a question or a review never takes the field's place.
  "result",
  "approval",
  "question",
  "decision",
  "plan",
  "research",
  "error",
  "plan-wait",
  "parts-ask",
  "parts-review",
  "composer",
]);

/**
 * The boxes whose buttons decide something. A result line that replaces one
 * keeps its height, so nothing moves under the pointer.
 */
export const DECIDES: ReadonlySet<FooterKind> = new Set([
  "approval",
  "question",
  "parts-ask",
  "decision",
  "parts-review",
  "plan",
  "signed-out",
  "setup-failed",
]);

/** States in which the task takes no more messages. */
export const ENDED: ReadonlySet<AgentStatus["state"]> = new Set(["stopped", "failed"]);

/** The one box the footer shows for `state`. */
export function footerBox(state: FooterState): FooterBox {
  // The result line stays until the task moves on or something else waits, and at least RESULT_MS.
  const waits = state.approval ?? state.question ?? state.partsAsk[0] ?? state.decision ?? state.partsReview[0];
  const { answered } = state;
  if (answered && (state.now - answered.at < RESULT_MS || (!waits && !state.moved)))
    return { kind: "result", text: answered.text };
  if (state.approval) return { kind: "approval", request: state.approval };
  if (state.question) return { kind: "question", entry: state.question, entries: state.questions ?? [state.question] };
  if (state.partsAsk.length > 0) return { kind: "parts-ask", parts: state.partsAsk };
  if (state.signedOut) return { kind: "signed-out", message: state.signedOut };
  if (state.setupFailed) return { kind: "setup-failed" };
  if (state.decision) return { kind: "decision", review: state.decision };
  if (state.partsReview.length > 0) return { kind: "parts-review", reviews: state.partsReview };
  const ended = ENDED.has(state.status.state);
  if (ended) return state.resumable ? { kind: "resume", interrupted: state.interrupted } : { kind: "ended" };
  const idle = state.status.state === "idle";
  if (state.planReady && idle) return { kind: "plan" };
  if (state.report && idle) return { kind: "research" };
  if (state.planWait !== null && idle)
    return { kind: "plan-wait", until: state.planWait, retry: state.waitRetry === true };
  if (state.turnFailed && idle) return { kind: "error" };
  return { kind: "composer" };
}
