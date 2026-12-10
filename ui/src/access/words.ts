// Every sentence of the access model (docs/specs/redesign-board.md, A1;
// ADR 0019), in one file, each in its two variants: where a sandbox the core
// trusts contains the agents, and where none does. The sentences are the
// ones the critics signed off (ROUND-2 rule 1, ROUND-3 rule 5): nothing here
// says "never" or "nothing" about a check Ovra makes on what the agent names
// when no sandbox backs it.

import type { AccessLevel, ExtEventName, ExtRow } from "../lib/protocol";

/** Where the agents run: in a sandbox the core trusts, or not; `computer` names the machine ("this Mac"). */
export type Here = { sandbox: boolean; computer: string };

export const LEVEL_NAMES: Record<AccessLevel, string> = {
  ask_first: "Ask first",
  edit_files: "Edit files",
  work_alone: "Work alone",
  auto: "Auto",
  bypass: "Bypass",
};

/**
 * The line under a level's name: what it does without asking, as far as the
 * core does it today. Reads still ask at Ask first where levels do
 * not count, and without a sandbox Work alone runs plain commands only after
 * the second press: the lines say so instead of the target's words.
 */
export function levelLine(level: AccessLevel, here: Here, counts: boolean, commands = false): string {
  switch (level) {
    case "ask_first":
      // Reads inside its folders never ask where levels count (AC2); keys and passwords still do.
      return counts ? "Reads freely. Asks before changes." : "Asks before every change.";
    case "edit_files":
      return "Edits a copy. Asks before commands.";
    case "work_alone":
      // Without a sandbox, plain commands run only after the second press (AC6, `unsandboxed_commands`).
      if (here.sandbox) return "Edits a copy and runs commands.";
      return commands ? "Edits a copy and runs plain commands." : "Edits a copy and runs commands that only read.";
    case "auto":
      // ADR 0032: Claude's own auto mode decides; Ovra's switches ask.
      return "Claude decides each step. Risky ones ask.";
    case "bypass":
      return "Does anything you can. Nothing asks.";
  }
}

/**
 * The grey line under the levels (ROUND-2 rule 1), or null where it would
 * not hold for the level: Auto and Bypass run the agent itself outside the
 * sandbox (Auto keeps only its commands in it where that works, ADR 0026).
 */
export function sandboxSentence(here: Here, level: AccessLevel): string | null {
  if (!here.sandbox)
    return `${capital(here.computer)} has no sandbox. Ovra cannot limit what a command does once it runs.`;
  if (level === "auto" || level === "bypass") return null;
  return "Agents here run in a sandbox, kept to their folders and allowed sites.";
}

/** The mark beside the level a new project starts with. */
export function suggested(here: Here): string {
  return `Suggested on ${here.computer}`;
}

/**
 * The risk sentence a level shows before the second press, or null when one
 * press is enough. Without a sandbox, a level above Ask first needs the
 * person's yes once (`Policy.unsandboxed`), since nothing else lets it count.
 */
/** `direct`: the task works in the person's project folder itself, with no copy to discard. */
export function riskSentence(level: AccessLevel, here: Here, levelsCount: boolean, direct = false): string | null {
  switch (level) {
    case "ask_first":
      return null;
    case "edit_files":
      return here.sandbox || levelsCount
        ? null
        : `On ${here.computer}, levels work only after you say yes. Then the agent edits a copy without asking.`;
    case "work_alone":
      return here.sandbox ? null : sandboxSentence(here, level);
    case "auto":
      return `${AUTO_RISK}${direct ? " There is no copy to discard." : ""}`;
    case "bypass":
      return `${BYPASS_RISK}${direct ? " There is no copy to discard." : ""}${here.sandbox ? " Its commands run outside the sandbox." : ""}`;
  }
}

/** Under a task at Auto: the folders whose stricter rules still ask, set in Settings > Access > Folders. */
export function stayLine(folders: string[]): string {
  const rules = folders.length === 1 ? "This folder rule still asks" : "These folder rules still ask";
  return `${rules}: ${folders.join(", ")}. Change ${folders.length === 1 ? "it" : "them"} in Settings > Access > Folders.`;
}

/** In the project's Bypass box: a schedule starts a task at Auto at most, unless the schedule itself says Bypass (ADR 0017). */
export const SCHEDULED = "Scheduled tasks run at Auto unless a schedule says Bypass.";

/** The risk box's button: short, so it never wraps; what else it does is said in the box (`alsoRuns`). */
export function confirmLabel(level: AccessLevel): string {
  return `Use ${LEVEL_NAMES[level]}`;
}

/** Auto's risk sentence (ADR 0032): Claude's own check decides, and it can be wrong. */
const AUTO_RISK =
  "The agent works as you without asking. Claude's check stops risky steps, such as a force push or sending a key out; it can miss one.";

/** Bypass's risk sentence: what Auto still asks about runs too. */
const BYPASS_RISK =
  "Nothing asks: the agent can use keys and passwords, push, and change Ovra's settings, as you. Only your Deny rules still refuse. The activity log keeps what Ovra allowed.";

/** The red mark in a task's header at Bypass; its tooltip. */
export const BYPASS_MARK = "Nothing asks in this task. Change its access";

/** In the risk box: the waiting work its button also runs, said before the press. */
export function alsoRuns(waiting: Waiting): string | null {
  return waiting.count > 0 ? `The ${waitingText(waiting)} then ${waiting.count === 1 ? "runs" : "run"}.` : null;
}

/** The task's requests that wait for the person: how many, and whether all are commands. */
export type Waiting = { count: number; commands: boolean };

function waitingText({ count, commands }: Waiting): string {
  const what = commands ? "command" : "request";
  return count === 1 ? `1 waiting ${what}` : `${count} waiting ${what}s`;
}

/** Under the project's risk box: a new default leaves running tasks at their own level. */
export const RUNNING_KEEP = "Running tasks keep their level.";

/**
 * In Work alone's risk box without a sandbox, while its commands still ask:
 * the press is a project switch (ADR 0019, D2), so the box says how far it
 * reaches. It says what Work alone's line says after the yes, no more.
 */
export function commandsReach(here: Here, project: string): string {
  return `Plain commands then run without asking in every Work alone task in ${project} on ${here.computer}, running ones too. Installs, network and deletes still ask.`;
}

/** In the risk box of a task: what the yes to levels without a sandbox changes beyond the task. */
export function optInReach(here: Here, project: string, newTasks: AccessLevel): string {
  return `For every task in ${project} on ${here.computer}. New tasks start with ${LEVEL_NAMES[newTasks]}.`;
}

/** What the marks beside a task's level mean, in their tooltip. */
export const MARK_MEANS: Record<string, string> = {
  "Network open": "Its sandbox lets commands reach any site.",
};

/** A task in the person's own folder: why it offers only Ask first, Auto and Bypass. */
export const OWN_FOLDER = "It works in your folder, so it asks before each change at Ask first.";

/** Under a split task's levels: what its parts get. */
export const PARTS_USE = "Its agents use this level, or less where their role allows less.";

/** The "Always asks, even at Auto" list (ADR 0032, amendment 2026-12-08): what Claude's own check does not decide. */
export const ALWAYS_ASKS: { title: string; line: string }[] = [
  {
    title: "Ovra's own rules and data",
    line: "These settings, the activity log, .ovra/, other tasks' copies and folders you made stricter. No agent tool can change these.",
  },
  {
    title: "Deploy branches and pull requests",
    line: "A push to a branch named as a deploy target, such as production or release/…, or to an open pull request's branch.",
  },
  {
    title: "Agents other than Claude",
    line: "Gemini and Codex have no check of their own, so keys and passwords, pushes, gh and the agent's own settings ask too.",
  },
];

/**
 * "What leaves this computer" in Settings > Access (LAW-1): what goes out,
 * to whom, and what only goes out once the person turns it on or asks.
 * Ovra itself fetches from the project's git remote (the git panel)
 * and the grammars in `languages/downloads.json`, and sends no usage
 * data; the agent's own program talks to its company.
 */
export function leaves(here: Here): { title: string; line: string }[] {
  return [
    {
      title: "To the agent's company",
      line: "Your task, the files the agent reads and the output of its commands. Claude sends them to Anthropic, Gemini to Google, Codex to OpenAI, under your own account.",
    },
    {
      title: "Sites",
      line: here.sandbox
        ? "Agents' commands reach only the sites under Network and the agent's company. Ovra refuses the rest and logs it. A task at Auto or Bypass can reach any site."
        : `${capital(here.computer)} has no sandbox, so an agent's command can reach any site.`,
    },
    {
      title: "Only when you turn it on or ask",
      line: "Pushes to your git remote and pull requests on GitHub; tasks, changes and requests on a paired phone (a notice to it has no text); tasks on a remote machine; a task's agents sent to Claude's cloud, which take the project's code to GitHub and Anthropic.",
    },
    {
      title: "Ovra itself",
      line: "It asks your project's git remote for new commits now and then. The first time you open a Swift, Kotlin, C++, C#, Ruby, PHP or shell file, it fetches that language's colouring from jsDelivr, or unpkg or GitHub if that fails. It sends no usage data.",
    },
  ];
}

const EXT_WHEN: Record<ExtEventName, string> = {
  "file.saved": "when you save a file",
  "task.started": "when a task starts",
  "task.ended": "when a task ends",
};

/** "a", "a and b", "a, b and c". */
function joined(items: string[], and: string): string {
  return items.length < 2 ? (items[0] ?? "") : `${items.slice(0, -1).join(", ")} ${and} ${items[items.length - 1]}`;
}

/**
 * Below "What leaves this computer": each background extension on here, with its hosts and events.
 * Where no sandbox holds it, it runs only by "Run without the sandbox", and then its hosts limit nothing.
 */
export function extensionsLeave(rows: ExtRow[]): { title: string; line: string }[] {
  return rows.flatMap((row) => {
    const bg = row.background;
    if (!bg || !row.on || row.off_here || (row.needs_sandbox && !row.unsandboxed)) return [];
    const when = joined(
      bg.events.map((e) => EXT_WHEN[e]),
      "or",
    );
    const line = row.needs_sandbox
      ? `Gets what happened ${when}. Without the sandbox it can reach any site.`
      : bg.hosts.length
        ? `Sends what happened to ${joined(bg.hosts, "and")} ${when}.`
        : `Gets what happened ${when}. In the sandbox it reaches no site.`;
    return [{ title: `Extension ${row.name}`, line }];
  });
}

/** Under that list where no sandbox backs it. */
export function checksOnly(here: Here): string | null {
  return here.sandbox
    ? null
    : `${capital(here.computer)} has no sandbox, so Ovra checks these in each request. It cannot limit what a command does once it runs.`;
}

/**
 * The two opt-ins without a sandbox, each with what it means while on and off.
 * Without a sandbox the menus offer Ask first, Auto and Bypass, so the first
 * one only lets Ask first read the project's files unasked (AC2).
 */
export function levelsSwitch(on: boolean): string {
  return on
    ? "On. At Ask first, agents read the project's files without asking."
    : "Off. At Ask first, agents ask before reading files too.";
}

export function savedAnswersSwitch(here: Here, on: boolean, count: number): string {
  if (on)
    return `On. These run without asking. ${capital(here.computer)} has no sandbox, so Ovra cannot limit what they do.`;
  const rules = count === 1 ? "The 1 saved answer below asks" : `The ${count} saved answers below ask`;
  // The risk is said before the press that turns it on (ADR 0019, D10).
  const risk = `If you turn it on, saved commands run without asking, and on ${here.computer} Ovra cannot limit what they do.`;
  return count === 0
    ? `Off. In tasks without a sandbox, Always allow first asks you to turn this on. ${risk}`
    : `Off. In tasks without a sandbox, ${rules.charAt(0).toLowerCase()}${rules.slice(1)} again until you turn this on; tasks in a sandbox that limits the network use them. ${risk}`;
}

/** The row in Settings > Access while Work alone runs plain commands without a sandbox; it only turns off there. */
export function commandsRow(here: Here): { title: string; line: string } {
  return {
    title: `Commands at Work alone on ${here.computer}`,
    line: "On. Plain commands run without asking, in a task's separate copy. Ovra cannot limit what they do. To turn it on again, choose Work alone.",
  };
}

/** Under the person's rules: who can change them; without a sandbox, only as far as Ovra's checks go. */
export function onlyYou(here: Here): string {
  return here.sandbox
    ? "Only you change these. No agent and no file in the project can."
    : `Only you change these in Ovra. ${capital(here.computer)} has no sandbox, so Ovra checks this in each request.`;
}

/** The fixed last row of the folder list. */
export const EVERYTHING_ELSE = {
  title: "Everything else on this computer",
  line: "Open only while a task has Auto or Bypass.",
  level: "Asks first",
};

/**
 * The top of a task's "What it did without asking"; `cut` when the log gave
 * only its latest page, so "everything" would not be true.
 */
export function didAloneLead(steps: number, cut: boolean): string {
  const count = steps === 1 ? "1 step" : `${steps} steps`;
  if (steps === 0) return "It has not done anything without asking you.";
  return cut
    ? `The latest ${count} it took without asking you. Older ones are in the activity log.`
    : `${count} it took without asking you.`;
}

function capital(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/** The sandbox switch's line in Settings > Access: what it does now, or why it is not there although on. */
export function sandboxLine({ switch: on, reason }: { switch: boolean | null; reason: string | null }): string {
  if (on && reason) return `Not working: ${reason}.`;
  return on ? "Agents' commands stay in their folders." : "Agents' commands run as you.";
}

/** Auto's box, where the sandbox is off and can be turned on (docs/specs/sandbox-switch.md). */
export const SANDBOX_OFFER = "With the sandbox on, agents' commands stay in their folders.";
