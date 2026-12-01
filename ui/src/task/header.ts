// What the task sheet's header says about the task (docs/specs/redesign-board.md,
// T3): its state word, the same one its card says, with how long it waits for
// the person or has worked, and which repositories it changes.

import { type Needs, WORD, type Word, word } from "../kit/status";
import { span } from "../kit/time";
import type { AgentStatus } from "../lib/protocol";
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
  /** What of the task waits, from the Needs you list (as its card says); undefined: judged from the fields above. */
  needs?: Needs | null;
  now: number;
};

/** The state word with its time: "Wants approval · waiting 9 min", "Working · 12 min", "Kept". */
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
  const shown = word(input.status, input.review?.state ?? null, needs);
  const since =
    needs === "approval"
      ? input.approval?.asked_ms
      : needs === "question"
        ? input.question?.at_ms
        : needs === "review"
          ? input.review?.ready_ms
          : input.statusSince;
  const timed = needs !== null || shown === "working";
  const time = timed && since ? span(Math.max(0, input.now - since)) : null;
  const line = time ? `${WORD[shown]} · ${needs ? `waiting ${time}` : time}` : WORD[shown];
  return { word: shown, line };
}

/** The repositories a task changes, when it changes more than its project's own: "3 repositories". */
export function reposTag(names: string[]): string | null {
  return names.length > 1 ? `${names.length} repositories` : null;
}
