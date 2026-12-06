// What the setup page calls each choice, and what each means (spec
// docs/specs/coordinator-setup.md). A choice is [value, label, line]: the
// line shows under the picked one only, and as its tooltip.

import type { AfterKeep, Computer, Decides, Does, More, Pace } from "../../lib/protocol";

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

/** The Coordinator's own answers (More settings): Sonnet unless the person picks Opus. */
export const OWN_MODEL: readonly Choice<"sonnet" | "opus">[] = [
  ["sonnet", "Sonnet", "Its answers in the conversation run on Sonnet."],
  ["opus", "Opus", "Its answers run on Opus: slower, and they use your plan faster."],
];

/** "Check in after" (More settings): a task the Coordinator started that still works then gets one line asking whether to go on. */
export const CHECK_IN: readonly Choice<"off" | "1" | "2" | "4">[] = [
  ["off", "Off", "The Coordinator does not ask about long tasks."],
  ["1", "1 h", "A task still working after an hour gets one line asking whether to go on; it does not stop by itself."],
  ["2", "2 h", "A task still working after 2 hours gets one line asking whether to go on; it does not stop by itself."],
  ["4", "4 h", "A task still working after 4 hours gets one line asking whether to go on; it does not stop by itself."],
];

/** "Leave for me" (More settings): the share of the plan's five-hour window parts leave the person. */
export const LEAVE: readonly Choice<"off" | "10" | "20" | "30">[] = [
  ["off", "Off", "Parts may use all of your plan."],
  ["10", "10%", "No new part starts once 90% of your plan's five-hour window is used; running parts go on."],
  ["20", "20%", "No new part starts once 80% of your plan's five-hour window is used; running parts go on."],
  ["30", "30%", "No new part starts once 70% of your plan's five-hour window is used; running parts go on."],
];

/** "After Keep" (More settings): what happens to changes once kept. */
export const AFTER_KEEP: readonly Choice<AfterKeep>[] = [
  ["nothing", "Nothing", "Kept changes wait in your project for you to commit; Keep can be undone."],
  ["commit", "Commit", "Each Keep commits what it took in, named by the agent's summary; Keep can then not be undone."],
];

/** What More settings (`team.set_more`) changes from the default, in the folded row's words. */
export function moreDiffers(more: More): string[] {
  const done = more.done_means?.length ?? 0;
  return [
    ...(more.leave_for_me ? [`Leaves ${more.leave_for_me}% of plan`] : []),
    ...(more.after_keep === "commit" ? ["Commits after Keep"] : []),
    ...(more.check_in_after ? [`Checks in after ${more.check_in_after} h`] : []),
    ...(done > 0 ? [done === 1 ? "1 line of done" : `${done} lines of done`] : []),
    ...(more.model === "opus" ? ["Answers on Opus"] : []),
  ];
}
