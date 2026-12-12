// What the setup page calls each choice, and what each means (spec
// docs/specs/coordinator-setup.md). A choice is [value, label, line]: the
// line shows under the picked one only, and as its tooltip.

import { providerName } from "../../agents/providers.svelte";
import type {
  AfterKeep,
  Computer,
  Decides,
  Does,
  Lands,
  MergeRule,
  More,
  Pace,
  Reports,
  Setting,
  Template,
} from "../../lib/protocol";

export type Choice<T extends string> = readonly [T, string, string];

/** "How much it decides alone" (ADR 0028): never the access level, which has its own row under it. */
export const DECIDES: readonly Choice<Decides>[] = [
  ["asks", "Asks me", "Asks before it starts a task; you answer and keep."],
  ["balanced", "Balanced", "Starts tasks and answers what your rules settle."],
  ["alone", "On its own", "Also takes its own advice after 30 minutes and keeps checked work."],
];

/** "Speed" (the core's pace), its menu from the lightest to the fastest. */
export const PACE: readonly Choice<Pace>[] = [
  ["lite", "Lightest", "One agent on Sonnet. Your plan lasts longest."],
  ["economy", "Saver", "Up to two agents on Opus at medium effort."],
  ["standard", "Standard", "Opus, splits big tasks."],
  ["max", "Fast", "Agents in parallel at high effort, a check before Keep. Uses your plan about 3× faster."],
  ["ultra", "Fastest", "As Fast, on Fable when your plan has it. Uses your plan fastest."],
];

/** "Agents at once" (the core's computer share), named by the number. */
export const COMPUTER: readonly Choice<Computer>[] = [
  ["light", "2", "Light on the computer; they wait while it is busy."],
  ["balanced", "Auto", "As many as this computer fits; they wait when memory or CPU runs short."],
  ["most", "Up to 8", "Most of the computer; they wait only when it nearly runs out."],
];

export const DOES: readonly Choice<Does>[] = [
  ["plans", "Plans", "Leads the task and splits it."],
  ["builds", "Builds", "Changes files."],
  ["checks", "Checks", "Reads an agent's work before Keep."],
  ["researches", "Researches", "Only reads."],
];

/** The label of `value` among `choices`. */
export function labelOf<T extends string>(choices: readonly Choice<T>[], value: T): string {
  return choices.find(([v]) => v === value)?.[1] ?? value;
}

/** "Check in after" (More settings): a task the Coordinator started that still works then gets one line asking whether to go on. */
export const CHECK_IN: readonly Choice<"off" | "1" | "2" | "4">[] = [
  ["off", "Off", "The Coordinator does not ask about long tasks."],
  ["1", "1 h", "A task still working after an hour gets one line asking whether to go on; it does not stop by itself."],
  ["2", "2 h", "A task still working after 2 hours gets one line asking whether to go on; it does not stop by itself."],
  ["4", "4 h", "A task still working after 4 hours gets one line asking whether to go on; it does not stop by itself."],
];

/** "Leave for me" (More settings): the share of the plan's five-hour window parts leave the person. */
export const LEAVE: readonly Choice<"off" | "10" | "20" | "30">[] = [
  ["off", "No", "Agents may use all of your plan."],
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

/** "Tasks end as" (More settings): where a task's work lands (ADR 0045). */
export const LANDS: readonly Choice<Lands>[] = [
  [
    "auto",
    "Pull request when possible",
    "A pull request on GitHub or GitLab when gh or glab is signed in and the repository is private; otherwise Keep.",
  ],
  ["pull_request", "Pull request", "Always a pull request; Keep says why when one can't be opened."],
  ["keep", "Keep here", "Changes land in your project folder, as Keep does."],
];

/** "Merges pull requests" (More settings): the merge agreement (ADR 0045). */
export const MERGE: readonly Choice<MergeRule>[] = [
  ["ask", "Ask me", "Merge waits for your press."],
  ["unless_risky", "When checks pass, unless risky", "Big or risky ones wait for your press."],
  ["when_green", "When checks pass", "Every pull request that is ready and passes."],
];

/** Where tasks land when the project left it out: the core's default (`land.rs` DEFAULT). */
export const DEFAULT_LANDS: Lands = "auto";

/** "Replies to comments" (More settings): an agent's reply goes on the server by itself, or waits for Post. */
export const REPLIES: readonly Choice<"post" | "wait">[] = [
  ["wait", "Wait for my Post", "Each reply waits on the task's pull request line until you press Post."],
  ["post", "Post them", "Agents' replies to review comments go on the server as you, signed as from an Ovra agent."],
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

/** "Quiet hours": what the switch's line says while it is on. */
export const QUIET_LINE = "Only what must be answered reaches your phone; the rest waits for one line when they end.";

/** What the folded More (`team.set_more`) changes from the default, in its row's words. */
export function moreDiffers(more: More): string[] {
  const done = more.done_means?.length ?? 0;
  /** After Keep counts only where tasks keep. */
  const keeps = (more.lands ?? DEFAULT_LANDS) === "keep";
  return [
    ...(more.leave_for_me ? [`Leaves ${more.leave_for_me}% of plan`] : []),
    ...(keeps && more.after_keep === "commit" ? ["Commits after Keep"] : []),
    ...(keeps && more.after_keep === "push" ? ["Pushes after Keep"] : []),
    ...(keeps && more.after_keep === "pull_request" ? ["Opens a pull request after Keep"] : []),
    ...(more.lands && more.lands !== DEFAULT_LANDS ? [`Tasks end as: ${labelOf(LANDS, more.lands)}`] : []),
    ...(more.merge && more.merge !== "ask" ? [`Merges: ${labelOf(MERGE, more.merge)}`] : []),
    ...(more.replies ? ["Posts agents' replies"] : []),
    ...(more.at_limit ? [`Switches at Claude's limit`] : []),
    ...(more.check_in_after ? [`Checks in after ${more.check_in_after} h`] : []),
    ...(done > 0 ? [done === 1 ? "1 line of done" : `${done} lines of done`] : []),
  ];
}

/** One proposed change (`SET` line) as the card says it: "Speed: Fast". */
export function settingWords(change: Setting): string {
  switch (change.key) {
    case "decides":
      return `Decides alone: ${labelOf(DECIDES, change.decides)}`;
    case "pace":
      return `Speed: ${labelOf(PACE, change.pace)}`;
    case "computer":
      return `Agents at once: ${labelOf(COMPUTER, change.computer)}`;
    case "parts":
      return `Does the work: ${change.template ?? "Claude"}`;
    case "checks":
      return `Checks before Keep: ${change.template ?? "nobody"}`;
    case "reports":
      return `Tell me: ${labelOf(REPORTS, change.reports)}`;
    case "quiet":
      return change.quiet ? `Quiet hours: ${change.quiet.from}–${change.quiet.to}` : "Quiet hours: Off";
    case "check_in":
      return `Check in after: ${change.hours ? `${change.hours} h` : "Off"}`;
    case "leave_for_me":
      return `Keep some of my plan: ${change.percent ? `${change.percent}%` : "No"}`;
    case "after_keep":
      return `After Keep: ${labelOf(AFTER_KEEP, change.after_keep)}`;
    case "lands":
      return `Tasks end as: ${change.lands ? labelOf(LANDS, change.lands) : "Default"}`;
    case "merge":
      return `Merges pull requests: ${labelOf(MERGE, change.merge)}`;
    case "at_limit":
      return `When Claude hits its limit: ${change.template ?? "Wait"}`;
  }
}
