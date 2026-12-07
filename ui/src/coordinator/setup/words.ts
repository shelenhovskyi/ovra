// What the setup page calls each choice, and what each means (spec
// docs/specs/coordinator-setup.md). A choice is [value, label, line]: the
// line shows under the picked one only, and as its tooltip.

import { providerName } from "../../agents/providers.svelte";
import type { AfterKeep, Computer, Decides, Does, More, Pace, Reports, Setting, Template } from "../../lib/protocol";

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
  ["economy", "Economy", "Two agents at a time at most, on Sonnet, no check before Keep."],
  ["standard", "Standard", "Splits work as the task needs."],
  ["max", "Max", "Agents in parallel, Opus for hard ones, a check before Keep. Uses your plan about 3× faster."],
];

export const COMPUTER: readonly Choice<Computer>[] = [
  ["light", "Light", "2 agents at once; they wait while the computer is busy."],
  ["balanced", "Balanced", "3 agents at once; they wait when memory or CPU runs short."],
  ["most", "Most of it", "6 agents at once; they wait only when memory or CPU nearly runs out."],
];

export const DOES: readonly Choice<Does>[] = [
  ["plans", "Plans", "Leads the task: plans it and splits it among agents."],
  ["builds", "Builds", "Does an agent's share: changes files."],
  ["checks", "Checks", "Reads an agent's work before Keep."],
  ["researches", "Researches", "Does an agent's share that only reads."],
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
  ["off", "Off", "Agents may use all of your plan."],
  ["10", "10%", "No new agent starts once 90% of your plan's five-hour window is used; running agents go on."],
  ["20", "20%", "No new agent starts once 80% of your plan's five-hour window is used; running agents go on."],
  ["30", "30%", "No new agent starts once 70% of your plan's five-hour window is used; running agents go on."],
];

/** "After Keep" (More settings): what happens to changes once kept. */
export const AFTER_KEEP: readonly Choice<AfterKeep>[] = [
  ["nothing", "Nothing", "Kept changes wait in your project for you to commit; Keep can be undone."],
  ["commit", "Commit", "Each Keep commits what it took in, named by the agent's summary; Keep can then not be undone."],
  ["push", "Push", "Also pushes the kept work to the task's own branch on origin, never another branch."],
  [
    "pull_request",
    "Pull request",
    "Also opens a pull request from the task's own branch, as Create pull request would.",
  ],
];

/**
 * "When Claude hits its limit" (More settings): wait for the reset, or start
 * a lead's new parts on one of `templates` (those that build on another agent).
 */
export function atLimit(templates: readonly Template[]): Choice<string>[] {
  return [
    ["wait", "Wait", "Agents wait for your plan's limit to reset, then go on by themselves."],
    ...templates.map((t): Choice<string> => {
      const agent = providerName(t.agent ?? "claude");
      return [t.name, agent, `While Claude waits for its limit, new agents start on ${agent} (${t.name}).`];
    }),
  ];
}

/** Templates a part can switch to at Claude's limit: they build, on another agent. */
export function switchesTo(templates: readonly Template[]): Template[] {
  return templates.filter((t) => (t.does ?? "builds") === "builds" && (t.agent ?? "claude") !== "claude");
}

/** "Reports" (More settings): when the Coordinator says how tasks go. */
export const REPORTS: readonly Choice<Reports>[] = [
  ["steps", "Each step", "Also a line each time a task finishes a step of its plan."],
  ["ends", "When a task ends", "A line when a task settles: done, waiting for you, or failed."],
  [
    "daily",
    "Once a day",
    "Finished work counts as read; one line at 9:00, or when quiet hours end, says what came. What needs you comes at once.",
  ],
];

/** "Quiet hours" (More settings). */
export const QUIET: readonly Choice<"off" | "on">[] = [
  ["off", "Off", "Questions and reports come when they happen."],
  [
    "on",
    "On",
    "In these hours only what must be answered reaches your phone; the rest waits for one line when they end.",
  ],
];

/** What More settings (`team.set_more`) changes from the default, in the folded row's words. */
export function moreDiffers(more: More): string[] {
  const done = more.done_means?.length ?? 0;
  return [
    ...(more.leave_for_me ? [`Leaves ${more.leave_for_me}% of plan`] : []),
    ...(more.after_keep === "commit" ? ["Commits after Keep"] : []),
    ...(more.after_keep === "push" ? ["Pushes after Keep"] : []),
    ...(more.after_keep === "pull_request" ? ["Opens a pull request after Keep"] : []),
    ...(more.at_limit ? [`Switches at Claude's limit`] : []),
    ...(more.reports === "steps" ? ["Reports each step"] : more.reports === "daily" ? ["Reports once a day"] : []),
    ...(more.quiet ? [`Quiet ${more.quiet.from}–${more.quiet.to}`] : []),
    ...(more.check_in_after ? [`Checks in after ${more.check_in_after} h`] : []),
    ...(done > 0 ? [done === 1 ? "1 line of done" : `${done} lines of done`] : []),
    ...(more.model === "opus" ? ["Answers on Opus"] : []),
  ];
}

/** One proposed change (`SET` line) as the card says it: "Pace: Max". */
export function settingWords(change: Setting): string {
  switch (change.key) {
    case "decides":
      return `Decides: ${labelOf(DECIDES, change.decides)}`;
    case "pace":
      return `Pace: ${labelOf(PACE, change.pace)}`;
    case "computer":
      return `Computer: ${labelOf(COMPUTER, change.computer)}`;
    case "parts":
      return `Does the work: ${change.template ?? "Claude"}`;
    case "checks":
      return `Checks before Keep: ${change.template ?? "nobody"}`;
    case "reports":
      return `Reports: ${labelOf(REPORTS, change.reports)}`;
    case "quiet":
      return change.quiet ? `Quiet hours: ${change.quiet.from}–${change.quiet.to}` : "Quiet hours: Off";
    case "check_in":
      return `Check in after: ${change.hours ? `${change.hours} h` : "Off"}`;
    case "leave_for_me":
      return `Leave for me: ${change.percent ? `${change.percent}%` : "Off"}`;
    case "after_keep":
      return `After Keep: ${labelOf(AFTER_KEEP, change.after_keep)}`;
    case "at_limit":
      return `When Claude hits its limit: ${change.template ?? "Wait"}`;
    case "model":
      return `Its own model: ${change.model === "opus" ? "Opus" : "Sonnet"}`;
  }
}
