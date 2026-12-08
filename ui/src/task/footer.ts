// The task sheet's footer (docs/specs/redesign-board.md, T4a): everything the
// person must act on sits there, one box at a time. This picks the box for a
// task's state; the boxes are drawn by Footer.svelte. After an answer the
// same place holds a result line (ROUND-3 rule 1): nothing that can be
// pressed lands where a decision button was.

import { reportSections } from "../agents/sections";
import type { NavigationAsk } from "../browser/browser.svelte";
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
  /** It had finished its turn when Ovra quit: a reply goes on as to a finished task. */
  idleAtQuit?: boolean;
  /** The first request of the open session that waits for the person. */
  approval: PermissionRequest | null;
  /** The first site the open session's browser waits to open, or to run a script on. */
  site?: NavigationAsk | null;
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
  | { kind: "site"; ask: NavigationAsk }
  // The questions themselves are cards at the end of the conversation (AskCards): this box only keeps the
  // composer and tells the header that something waits below.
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
  "site",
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
  "site",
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
  const waits =
    state.approval ?? state.site ?? state.question ?? state.partsAsk[0] ?? state.decision ?? state.partsReview[0];
  const { answered } = state;
  if (answered && (state.now - answered.at < RESULT_MS || (!waits && !state.moved)))
    return { kind: "result", text: answered.text };
  if (state.approval) return { kind: "approval", request: state.approval };
  if (state.site) return { kind: "site", ask: state.site };
  if (state.question) return { kind: "question", entry: state.question, entries: state.questions ?? [state.question] };
  if (state.partsAsk.length > 0) return { kind: "parts-ask", parts: state.partsAsk };
  if (state.signedOut) return { kind: "signed-out", message: state.signedOut };
  if (state.setupFailed) return { kind: "setup-failed" };
  if (state.decision) return { kind: "decision", review: state.decision };
  if (state.partsReview.length > 0) return { kind: "parts-review", reviews: state.partsReview };
  const ended = ENDED.has(state.status.state);
  // A task that had finished when Ovra quit reads as finished, so the reply box is the usual one (sending resumes it).
  if (ended && state.resumable && state.idleAtQuit && !state.interrupted) return { kind: "composer" };
  if (ended) return state.resumable ? { kind: "resume", interrupted: state.interrupted } : { kind: "ended" };
  const idle = state.status.state === "idle";
  if (state.planReady && idle) return { kind: "plan" };
  if (state.report && idle) return { kind: "research" };
  if (state.planWait !== null && idle)
    return { kind: "plan-wait", until: state.planWait, retry: state.waitRetry === true };
  if (state.turnFailed && idle) return { kind: "error" };
  return { kind: "composer" };
}

/** A list item's marker, and runs of white space: what tells two copies of one question apart. */
const flat = (text: string) =>
  text
    .replace(/^\s*(?:[-*+]|\d+[.)])\s+/gm, "")
    .replace(/\s+/g, " ")
    .trim();

/**
 * Whether the lead's board question `entry` is the Needs you of its last
 * answer `answer` (the core puts it on the board from there): the
 * conversation shows it with its own answer boxes, so the footer leaves it
 * out rather than ask it twice. A question with options, settings or an
 * action is a card the answer's Needs you leaves out (`OpenTask.asks`):
 * the footer asks that one, or nothing would.
 */
export function askedInAnswer(entry: BoardEntry, answer: string | null): boolean {
  if (!answer || entry.author.kind !== "coordinator" || entry.body.kind !== "question") return false;
  const { options, settings, done } = entry.body;
  if (options?.length || settings?.length || done) return false;
  const needs = reportSections(answer)?.sections.find((s) => s.needs);
  const asked = flat(entry.body.text);
  return needs !== undefined && asked !== "" && flat(needs.text).includes(asked);
}
