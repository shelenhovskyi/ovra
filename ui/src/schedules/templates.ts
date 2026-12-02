// Ready-made schedules the person can start from in Add schedule. A
// template only fills the form; the person still saves it, and may change
// every field first (ADR 0017: the prompt is theirs once saved).

import type { ScheduleKind } from "../lib/protocol";

export type Template = {
  name: string;
  prompt: string;
  kind: ScheduleKind;
  days: number[];
  time: string;
};

/** A read-only look at what changed overnight, every morning at 08:00. */
export const MORNING_SUMMARY: Template = {
  name: "Morning summary",
  prompt: [
    "Write a short morning summary of this project for me.",
    "Look at what changed in the last 24 hours: new commits on every local branch (git log --all --since=24.hours),",
    "changes that are not committed yet, and branches that have not moved for a week.",
    "Group the changes by topic in a few bullet points, name anything that looks risky, broken or unfinished,",
    "and end with at most five things worth my attention today, most important first.",
    "Change nothing. Keep it under 300 words. If nothing changed, say so in one line.",
  ].join(" "),
  kind: "research",
  days: [1, 2, 3, 4, 5, 6, 7],
  time: "08:00",
};
