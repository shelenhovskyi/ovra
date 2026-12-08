// What the task sheet's header says about the task (docs/specs/redesign-board.md,
// T3): its state word, the same one its card says, with how long it waits for
// the person or has worked, and which repositories it changes.

import { isBusy, stillWorks } from "../agents/status";
import { type Needs, WORD, type Word, word } from "../kit/status";
import { aheadText, span } from "../kit/time";
import type { AgentStatus, SessionInfo } from "../lib/protocol";
import type { BoardEntry } from "../lib/protocol/board";
import type { PermissionRequest } from "../lib/protocol/permissions";
import type { ReviewItem } from "../lib/protocol/review";

export type HeaderInput = {
  status: AgentStatus;
  /** Since when the session is in its state (`SessionInfo.status_since_ms`). */
  statusSince: number | undefined;
  /** The task's review item, or null without one. */
  review: ReviewItem | null;
  /** What of the task waits for the person. */
  approval: PermissionRequest | null;
  question: BoardEntry | null;
  /** It cannot go on without the person: signed out, or a part's setup failed. */
  failed: boolean;
  /** What failed is a part's copy that could not be set up: the word is Setup failed. */
  setupFailed?: boolean;
  /** When Ovra continues it by itself: its plan hit its usage limit (`SessionInfo.plan_wait_ms`). */
  planWait?: number | null;
  /** The wait tries a turn that failed in passing again (`SessionInfo.wait_retry`). */
  waitRetry?: boolean;
  /** What of the task waits, from the Needs you list (as its card says); undefined: judged from the fields above. */
  needs?: Needs | null;
  /** Nothing works on a turn but work left in the background runs (`taskInBackground`). */
  background?: boolean;
  /** While the lead is not at work itself: what the task waits for (`waitingFor`). */
  waitingFor?: string | null;
  now: number;
};

/** The state word with its time: "Wants approval", "Ready for review · waiting 2 h", "Working · 12 min", "Kept". */
export function headerState(input: HeaderInput): { word: Word; line: string } {
  const reviewWaits = input.review !== null && (input.review.state === "open" || input.review.state === "published");
  const idle = input.status.state === "idle" || input.status.state === "stopped";
  const needs: Needs | null =
    input.needs !== undefined
      ? input.needs
      : input.approval
        ? "approval"
        : input.question
          ? "question"
          : input.failed
            ? "failed"
            : reviewWaits && idle
              ? "review"
              : null;
  const planWait = input.planWait ?? null;
  const shown = word(
    input.status,
    input.review?.state ?? null,
    needs,
    input.setupFailed === true,
    planWait !== null && (input.waitRetry === true ? "retry" : true),
    input.background === true,
  );
  if ((shown === "waits-for-plan" || shown === "tries-again") && planWait !== null)
    return { word: shown, line: `${WORD[shown]} · until ${aheadText(planWait, input.now)}` };
  const since =
    needs === "approval"
      ? input.approval?.asked_ms
      : needs === "question"
        ? input.question?.at_ms
        : needs === "review"
          ? input.review?.ready_ms
          : input.statusSince;
  const timed = needs !== null || shown === "working" || shown === "background";
  const waited = since ? Math.max(0, input.now - since) : null;
  // A wait shorter than an hour is not worth a word (docs/glossary.md); work's own time is.
  const time = timed && waited !== null && (needs === null || waited >= HOUR) ? span(waited) : null;
  // Ovra kept it for the person (docs/specs/auto-keep.md): the word says who did.
  const plain = shown === "kept" && input.review?.auto_kept ? "Kept automatically" : WORD[shown];
  const line = time ? `${plain} · ${needs ? `waiting ${time}` : time}` : plain;
  // A working task whose lead's turn ended says what still runs (owner, 2026-12-08: "what is it doing?").
  const waits = (shown === "working" || shown === "background") && input.waitingFor;
  if (waits) return { word: shown, line: `${plain} · waiting for ${waits}${time ? ` · ${time}` : ""}` };
  return { word: shown, line };
}

/**
 * What a task waits for while its lead (`all[0]`) is not at work on a turn: the parts still at
 * work, by name, else what the lead left running in the background. Null while the lead works,
 * or when nothing runs. A watch (the agent's Monitor) is no work and is not named.
 */
export function waitingFor(all: readonly Pick<SessionInfo, "status" | "background" | "title">[]): string | null {
  const [lead, ...parts] = all;
  if (!lead || isBusy(lead.status) || lead.status.state === "queued") return null;
  const names = parts.filter(stillWorks).map((s) => s.title.trim() || "an agent");
  const jobs =
    names.length > 0
      ? names
      : (lead.background ?? []).filter((j) => j.kind !== "watch").map((j) => j.description.trim() || "background work");
  const [first] = jobs;
  if (first === undefined) return null;
  return jobs.length === 1 ? first : `${first} and ${jobs.length - 1} more`;
}

const HOUR = 60 * 60 * 1000;

const ITEM_TITLE = /^Item \d+ of the answer to "(.+)":?$/s;

/**
 * The task an item task came from ("Do 1, 3 and 5" on an answer): its title
 * names the question it answers, the title of the task that asked it. Null
 * for any other task, or when that task is gone.
 */
export function answerSource<T extends { id: string; title: string; project: string }>(
  task: T,
  all: Iterable<T>,
): T | null {
  const asked = ITEM_TITLE.exec(task.title.trim())?.[1];
  if (!asked) return null;
  for (const other of all) {
    if (other.id === task.id || other.project !== task.project) continue;
    const title = other.title.trim();
    // A long title is cut with an ellipsis: its start then names the question.
    const stem = title.replace(/(…|\.\.\.)$/, "");
    if (title === asked || (stem !== title && stem.length > 0 && asked.startsWith(stem))) return other;
  }
  return null;
}
