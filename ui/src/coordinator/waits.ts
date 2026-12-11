// What the Coordinator lists on its page as waiting for the person
// (redesign-list.md, fix 6): "Asks you · Rate-limit the public API · Answer".
// One row per task, in the Needs you list's order, with the word of the first
// thing of it that waits. Pure: the caller passes the list and the titles.

import { WORD, type Word } from "../kit/status";
import type { Need } from "../needs/queue";

/** How long without the person counts as a break, as in Focus. */
const BREAK_MS = 10 * 60_000;

export type Wait = { need: Need; word: string };

/** What an answer given in a row did, in words; `review` when it was a decision on changes. */
export type Said = { text: string; review: boolean };

/** What a row opens in place: the approval box, the decision bar, or nothing (its title opens the task). */
export type Inline = "approval" | "review" | null;

/**
 * What a row of each kind opens in place: an approval box for a request to
 * allow something, the decision bar for changes (a failed check too, with
 * Ask the agent to fix it and Keep anyway); null when the row opens the task.
 * Every kind is named, so a new one cannot fall through to an empty card.
 */
const INLINE = {
  tool: "approval",
  site: "approval",
  review: "review",
  check: "review",
  "pr-check": null,
  question: null,
  plan: null,
  "signed-out": null,
  failed: null,
  setup: null,
} as const satisfies Record<Need["what"], Inline>;

export function inline(need: Need): Inline {
  return INLINE[need.what];
}

function wordOf(need: Need): Word {
  if (need.what === "check" || need.what === "pr-check") return "check-failed";
  if (need.what === "setup" && !need.allow) return "setup-failed";
  switch (need.kind) {
    case "approval":
      return "wants-approval";
    case "question":
      return "asks-you";
    case "review":
      return "ready-for-review";
    case "failed":
      return "failed";
  }
}

/** One row per task of `project` that waits, first thing first. */
export function waits(list: readonly Need[], inProject: (lead: Need["lead"]) => boolean): Wait[] {
  const seen = new Set<string>();
  const rows: Wait[] = [];
  for (const need of list) {
    // Board questions have their own rows under these (Questions.svelte).
    if (need.what === "question" || seen.has(need.lead) || !inProject(need.lead)) continue;
    seen.add(need.lead);
    rows.push({ need, word: WORD[wordOf(need)] });
  }
  return rows;
}

/** How long the person was away, "40 min", "1 h 11 min" or "9 h", after a break of ten minutes or more; null after a shorter one. */
export function awayWords(ms: number): string | null {
  if (ms < BREAK_MS) return null;
  const minutes = Math.round(ms / 60_000);
  if (minutes < 60) return `${minutes} min`;
  if (minutes < 120) return minutes === 60 ? "1 h" : `1 h ${minutes - 60} min`;
  return `${Math.round(minutes / 60)} h`;
}
