// What the Coordinator lists on its page as waiting for the person
// (redesign-list.md, fix 6): "Asks you · Rate-limit the public API · Answer".
// One row per task, in the Needs you list's order, with the word of the first
// thing of it that waits. Pure: the caller passes the list and the titles.

import { WORD, type Word } from "../kit/status";
import type { Need } from "../needs/queue";

/** How long without the person counts as a break, as in Focus. */
const BREAK_MS = 10 * 60_000;

export type Wait = { need: Need; word: string; verb: string };

function wordOf(need: Need): Word {
  if (need.what === "check" || need.what === "pr-check") return "check-failed";
  if (need.what === "setup") return "setup-failed";
  switch (need.kind) {
    case "approval":
      return "wants-approval";
    case "question":
      return "asks-you";
    case "review":
      return "ready-for-review";
    case "failed":
      return "stopped";
  }
}

const VERB: Record<Need["kind"], string> = { approval: "Look", question: "Answer", review: "Review", failed: "Look" };

/** One row per task of `project` that waits, first thing first. */
export function waits(list: readonly Need[], inProject: (lead: Need["lead"]) => boolean): Wait[] {
  const seen = new Set<string>();
  const rows: Wait[] = [];
  for (const need of list) {
    // Board questions have their own rows under these (Questions.svelte).
    if (need.what === "question" || seen.has(need.lead) || !inProject(need.lead)) continue;
    seen.add(need.lead);
    rows.push({ need, word: WORD[wordOf(need)], verb: VERB[need.kind] });
  }
  return rows;
}

/** "While you were away (40 minutes)." after a break of ten minutes or more; null after a shorter one. */
export function awayWords(ms: number): string | null {
  if (ms < BREAK_MS) return null;
  const minutes = Math.round(ms / 60_000);
  if (minutes < 120) return `While you were away (${minutes} minutes).`;
  return `While you were away (${Math.round(minutes / 60)} hours).`;
}
