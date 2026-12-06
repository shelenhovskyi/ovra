// What the setup page calls each choice, and what each means (spec
// docs/specs/coordinator-setup.md). A choice is [value, label, line]: the
// line shows under the picked one only, and as its tooltip.

import type { Computer, Decides, Does, Pace } from "../../lib/protocol";

export type Choice<T extends string> = readonly [T, string, string];

/** How much it decides alone (ADR 0028): never the access level. */
export const DECIDES: readonly Choice<Decides>[] = [
  [
    "asks",
    "Checks with you",
    "Asks before it starts a task; you answer the tasks' questions and keep their work. Access does not change.",
  ],
  [
    "balanced",
    "Balanced",
    "Starts tasks, answers what your rules settle, keeps work as Settings say. Access does not change.",
  ],
  [
    "alone",
    "On its own",
    "Also takes its recommendation after 30 minutes and keeps work that passed its check. Access does not change.",
  ],
];

export const PACE: readonly Choice<Pace>[] = [
  ["economy", "Economy", "Two parts at a time at most, Sonnet for parts, no check before Keep."],
  ["standard", "Standard", "Splits work as the task needs."],
  ["max", "Max", "Parts in parallel, Opus for hard ones, a check before Keep. Uses your plan about 3× faster."],
];

export const COMPUTER: readonly Choice<Computer>[] = [
  ["light", "Light", "2 agents at once; they wait while the computer is busy."],
  ["balanced", "Balanced", "3 agents at once; they wait when memory or CPU runs short."],
  ["most", "Most of it", "6 agents at once; they wait only when memory or CPU nearly runs out."],
];

export const DOES: readonly Choice<Does>[] = [
  ["plans", "Plans", "Leads the task: plans it and splits it into parts."],
  ["builds", "Builds", "Does a part: changes files."],
  ["checks", "Checks", "Reads a part's work before Keep."],
  ["researches", "Researches", "Does a part that only reads."],
];

/** The label of `value` among `choices`. */
export function labelOf<T extends string>(choices: readonly Choice<T>[], value: T): string {
  return choices.find(([v]) => v === value)?.[1] ?? value;
}
