// The five task states the person sees, one glyph and one word each, for every
// place that shows where a task is: the task list, Focus, Reviews and the
// phone. Words follow docs/glossary.md ("Words in the UI").

import type { AgentStatus, ReviewState, SessionInfo } from "../lib/protocol";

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

// The board's status words (docs/specs/redesign-board.md, P0-2): the one list
// every card, sheet header and the phone take a task's word from. "Done" is
// not one of them; `StatusKind` above stays for the old UI until phase 4.

export type Word =
  | "working"
  | "background"
  | "asks-you"
  | "wants-approval"
  | "ready-for-review"
  | "check-failed"
  | "setup-failed"
  | "failed"
  | "kept"
  | "discarded"
  | "no-changes"
  | "stopped"
  | "queued"
  | "waits-for-plan"
  | "tries-again";

export const WORD: Record<Word, string> = {
  working: "Working",
  // Work the agent left running (a test run): still Working to the person, who need not know where it runs (owner, 2026-12-08).
  background: "Working",
  "asks-you": "Asks you",
  "wants-approval": "Wants approval",
  "ready-for-review": "Ready for review",
  "check-failed": "Check failed",
  "setup-failed": "Setup failed",
  failed: "Failed",
  kept: "Kept",
  discarded: "Discarded",
  "no-changes": "Nothing to review",
  stopped: "Stopped",
  queued: "Queued",
  "waits-for-plan": "Waits for your plan",
  "tries-again": "Tries again soon",
};

/** A shape `StatusGlyph` draws: the five kinds, and two more that only the board's words use. */
/** `asks`: a question to the person, the needs-you dot with a "?" so it differs from an approval by shape. */
export type GlyphKind = StatusKind | "discarded" | "stopped" | "asks";

/** Each word's glyph. Queued and the other waits are a small clock (`still`), never a ring. */
export const WORD_GLYPH: Record<Word, { kind: GlyphKind; still?: boolean }> = {
  working: { kind: "working" },
  background: { kind: "working" },
  "asks-you": { kind: "asks" },
  "wants-approval": { kind: "needs-you" },
  "ready-for-review": { kind: "ready" },
  "check-failed": { kind: "failed" },
  "setup-failed": { kind: "failed" },
  failed: { kind: "failed" },
  kept: { kind: "done" },
  discarded: { kind: "discarded" },
  "no-changes": { kind: "done" },
  stopped: { kind: "stopped" },
  queued: { kind: "working", still: true },
  "waits-for-plan": { kind: "working", still: true },
  "tries-again": { kind: "working", still: true },
};

/**
 * The state a session's word goes by: one that is idle because the person
 * stopped its turn reads as stopped, not as a turn that finished; one whose
 * turn had finished when Ovra quit reads as finished, not as stopped.
 */
export function wordStatus(
  info: Pick<SessionInfo, "status" | "turn_stopped" | "background" | "idle_at_quit">,
): AgentStatus {
  if (inBackground(info)) return { state: "working" };
  if (info.idle_at_quit && info.status.state === "stopped") return { state: "idle" };
  return info.turn_stopped && info.status.state === "idle" ? { state: "stopped" } : info.status;
}

/**
 * Its turn ended while work it left in the background (a test run, a subagent) still runs: the
 * task is not done, and the agent goes on by itself once that work ends.
 */
export function inBackground(info: Pick<SessionInfo, "status" | "background">): boolean {
  return info.status.state === "idle" && worksInBackground(info);
}

/**
 * What a task waits for while its lead (`all[0]`) is not at work on a turn: the parts still at
 * work, by name, else what the lead left running in the background, in quotes. Null while the
 * lead works, or when nothing runs. A watch (the agent's Monitor) is no work and is not named.
 * Said as "Waiting for <this>" wherever a ring turns with nobody on a turn (owner, 2026-12-08).
 */
export function waitingFor(all: readonly Pick<SessionInfo, "status" | "background" | "title">[]): string | null {
  const [lead, ...parts] = all;
  if (!lead || BUSY.includes(lead.status.state) || lead.status.state === "queued") return null;
  const atWork = (s: Pick<SessionInfo, "status" | "background">) =>
    BUSY.includes(s.status.state) || s.status.state === "queued" || inBackground(s);
  const names = parts.filter(atWork).map((s) => s.title.trim() || "an agent");
  const jobs =
    names.length > 0
      ? names
      : lead.status.state === "idle"
        ? (lead.background ?? [])
            .filter((j) => j.kind !== "watch")
            .map((j) => `"${j.description.trim() || "background work"}"`)
        : [];
  const [first] = jobs;
  if (first === undefined) return null;
  return jobs.length === 1 ? first : `${first} and ${jobs.length - 1} more`;
}

/**
 * Whether an agent is still at work: the one rule the window goes by for "the task still works"
 * (docs/specs/flow-state.md, A). On a turn or waiting to start or go on with one (its copy being
 * prepared, an approval), idle with work left in the background, or waiting for its plan's limit
 * or a passing failure, after which it goes on by itself. A copy that could not be set up
 * (`setupFailed`) waits for the person, not for work. The core's twin is `orchestration/state.rs`;
 * both meet docs/specs/flow-state.cases.json.
 */
export function atWork(
  info: Pick<SessionInfo, "status" | "background" | "plan_wait_ms">,
  setupFailed = false,
): boolean {
  const { state } = info.status;
  if (state === "stopped") return false;
  if (info.plan_wait_ms != null) return true;
  switch (state) {
    case "queued":
    case "starting":
    case "working":
    case "waiting_for_approval":
      return true;
    case "preparing":
      return !setupFailed;
    case "idle":
      return worksInBackground(info);
    case "failed":
      return false;
  }
}

/** When the oldest work it left in the background started (watches aside), or null. */
export function backgroundSince(info: Pick<SessionInfo, "background">): number | null {
  const times = (info.background ?? []).filter((j) => j.kind !== "watch").map((j) => j.started_ms);
  return times.length > 0 ? Math.min(...times) : null;
}

/** Work it left in the background runs: a watch (the agent's Monitor) only waits, so it does not count. */
export function worksInBackground(info: Pick<SessionInfo, "background">): boolean {
  return (info.background ?? []).some((job) => job.kind !== "watch");
}

/**
 * The state a task's word goes by: its lead's (`all[0]`), unless any of its
 * sessions is still at work. A task whose part still runs is Working, never
 * Ready for review, even while its lead's turn has ended.
 */
export function taskStatus(
  all: readonly Pick<SessionInfo, "status" | "turn_stopped" | "background" | "idle_at_quit">[],
): AgentStatus {
  if (all.some((s) => BUSY.includes(s.status.state) || inBackground(s))) return { state: "working" };
  if (all.some((s) => s.status.state === "queued")) return { state: "queued" };
  const [lead] = all;
  return lead ? wordStatus(lead) : { state: "stopped" };
}

/** No session of the task works on a turn, but one left work running in the background. */
export function taskInBackground(all: readonly Pick<SessionInfo, "status" | "background">[]): boolean {
  return !all.some((s) => BUSY.includes(s.status.state)) && all.some(inBackground);
}

const BUSY: readonly AgentStatus["state"][] = ["preparing", "starting", "working", "waiting_for_approval"];

/** What of a task waits in the "needs you" list, by the list's kinds; null when nothing does. */
export type Needs = "approval" | "question" | "failed" | "review";

/**
 * A task's word. `needs` wins while something of the task waits for the
 * person, so an answer changes the word at once, before the agent's state
 * follows. `review`: the state of the task's review item, or null without
 * one. `setup`: the failure that waits is a part's copy that could not be
 * set up (it waits for Retry or Start anyway): Setup failed. Any other failure
 * is Failed, never Stopped: Stopped is what the person did, and a failure
 * told only by a red toast was lost on people who do not see red (CV-2). A task that finished its turn with nothing to review
 * says Nothing to review. `planWait`: an idle task whose plan hit its usage limit
 * goes on by itself once the limit resets: Waits for your plan; `"retry"`: its
 * turn failed in passing and Ovra tries it again: Tries again soon. `background`:
 * nothing works on a turn but work left in the background runs (`inBackground`).
 */
export function word(
  session: AgentStatus,
  review: ReviewState | null,
  needs: Needs | null,
  setup = false,
  planWait: boolean | "retry" = false,
  background = false,
): Word {
  const reviewOpen = review === "open" || review === "published";
  switch (needs) {
    case "approval":
      return "wants-approval";
    case "question":
      return "asks-you";
    case "failed":
      return reviewOpen ? "check-failed" : setup ? "setup-failed" : "failed";
    case "review":
      return "ready-for-review";
  }
  switch (session.state) {
    case "queued":
      return "queued";
    case "preparing":
    case "starting":
    case "working":
    case "waiting_for_approval":
      return background ? "background" : "working";
    case "idle":
    case "stopped":
    case "failed":
      if (planWait && session.state === "idle") return planWait === "retry" ? "tries-again" : "waits-for-plan";
      if (reviewOpen) return "ready-for-review";
      if (review === "rejected") return "discarded";
      if (review) return "kept";
      // Finished its turn with nothing to review: it changed no files.
      if (session.state === "failed") return "failed";
      return session.state === "idle" ? "no-changes" : "stopped";
  }
}
