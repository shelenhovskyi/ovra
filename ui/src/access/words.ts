// Every sentence of the access model (docs/specs/redesign-board.md, A1;
// ADR 0019), in one file, each in its two variants: where a sandbox the core
// trusts contains the agents, and where none does. The sentences are the
// ones the critics signed off (ROUND-2 rule 1, ROUND-3 rule 5): nothing here
// says "never" or "nothing" about a check Ovra makes on what the agent names
// when no sandbox backs it.

import type { AccessLevel } from "../lib/protocol";

/** Where the agents run: in a sandbox the core trusts, or not; `computer` names the machine ("this Mac"). */
export type Here = { sandbox: boolean; computer: string };

export const LEVEL_NAMES: Record<AccessLevel, string> = {
  ask_first: "Ask first",
  edit_files: "Edit files",
  work_alone: "Work alone",
  full_access: "Full access",
};

/** The line under a level's name: what it does without asking, as far as Ovra can keep it true here. */
export function levelLine(level: AccessLevel, here: Here): string {
  switch (level) {
    case "ask_first":
      return "Reads freely. Asks before every change.";
    case "edit_files":
      return "Edits files in its own copy. Asks before commands.";
    case "work_alone":
      return here.sandbox
        ? "Edits and runs commands in its own copy."
        : "Edits and runs commands. Nothing keeps a command inside its copy.";
    case "full_access":
      return "Asks only about 3 things. Works as you, on the whole computer.";
  }
}

/** The one grey line under the levels that never goes away (ROUND-2 rule 1). */
export function sandboxSentence(here: Here): string {
  return here.sandbox
    ? "Agents here run in a sandbox: outside their folders and allowed sites nothing is reachable."
    : `${capital(here.computer)} has no sandbox yet (a fence the system puts around an agent). Ovra checks what the agent names, but cannot contain what a command does once it runs.`;
}

/** The mark beside the level a new project starts with. */
export function suggested(here: Here): string {
  return here.sandbox ? "Suggested here" : `Suggested on ${here.computer}`;
}

/**
 * The risk sentence a level shows before the second press, or null when one
 * press is enough. Without a sandbox, a level above Ask first needs the
 * person's yes once (`Policy.unsandboxed`), since nothing else lets it count.
 */
export function riskSentence(level: AccessLevel, here: Here, levelsCount: boolean): string | null {
  switch (level) {
    case "ask_first":
      return null;
    case "edit_files":
      return here.sandbox || levelsCount
        ? null
        : `On ${here.computer} levels count only once you say so. The agent then edits files in its own copy without asking; Ovra checks every path it names, and commands still ask.`;
    case "work_alone":
      return here.sandbox
        ? null
        : `On ${here.computer} nothing contains a command once it runs. A wrong or tricked command can reach beyond these folders.`;
    case "full_access":
      return `The agent can change or delete anything your account can and use the network, without asking. Discard cannot undo what it changes outside its copy.${here.sandbox ? " This task leaves the sandbox." : ""}`;
  }
}

/** What still asks at Full access, said in the risk box. */
export const STILL_ASKS =
  "3 things still ask: keys and passwords, uploading beyond the task's own branch, Ovra's own rules.";

/** The risk box's button: "Use Work alone and run the 1 waiting command for every new task in spark". */
export function confirmLabel(level: AccessLevel, waiting: Waiting, project: string | null): string {
  const verb = level === "full_access" ? "Give full access" : `Use ${LEVEL_NAMES[level]}`;
  const run = waiting.count > 0 ? ` and run the ${waitingText(waiting)}` : "";
  const scope = project === null ? "" : ` for every new task in ${project}`;
  return `${verb}${run}${scope}`;
}

/** The task's requests that wait for the person: how many, and whether all are commands. */
export type Waiting = { count: number; commands: boolean };

function waitingText({ count, commands }: Waiting): string {
  const what = commands ? "command" : "request";
  return count === 1 ? `1 waiting ${what}` : `${count} waiting ${what}s`;
}

/** Under the project's risk box: a new default changes no running task. */
export const RUNNING_KEEP = "Tasks that are already running keep their level.";

/** A task in the person's own folder: why it offers only Ask first and Full access. */
export const OWN_FOLDER =
  "This task works in your project folder, not in a copy, so its edits and commands always ask below Full access.";

/** The "Always asks, even with full access" list (round-1 section 5.3, with the ROUND-3 sentences). */
export const ALWAYS_ASKS: { title: string; line: string }[] = [
  {
    title: "Keys and passwords",
    line: "Files like .env, *.pem, ~/.ssh, the keychain, and the first use of a key you gave Ovra.",
  },
  {
    title: "Uploading beyond the task's own branch",
    line: "Ovra never force-uploads. A command that names a forced upload always asks.",
  },
  {
    title: "Ovra's own rules and the agent's own settings",
    line: "These settings, the activity log, .ovra/, the agent's settings and hooks. No agent tool can change these. A command that names these files always asks.",
  },
];

/** Under that list where no sandbox backs it. */
export function checksOnly(here: Here): string | null {
  return here.sandbox ? null : `On ${here.computer} these are checks on what the agent names.`;
}

/** The two opt-ins without a sandbox, each with what it means while on and off. */
export function levelsSwitch(here: Here, on: boolean): string {
  return on
    ? `On. Edit files and Work alone count on ${here.computer}. Nothing contains what an allowed command then does.`
    : "Off. Every task asks as Ask first, whatever its level says.";
}

export function savedAnswersSwitch(here: Here, on: boolean, count: number): string {
  if (on)
    return `On. These run without asking. ${capital(here.computer)} has no sandbox, so nothing contains what they then do.`;
  const rules = count === 1 ? "The 1 saved answer below asks" : `The ${count} saved answers below ask`;
  return count === 0
    ? "Off. Always allow is not offered until you turn this on."
    : `Off. ${rules} again until you turn this on.`;
}

/** Above the person's rules: who can change them. */
export const ONLY_YOU = "Only you change these. No agent and no file in the project can.";

/** The fixed last row of the folder list. */
export const EVERYTHING_ELSE = {
  title: "Everything else on this computer",
  line: "Open only while a task has full access.",
  level: "Asks first",
};

/** The top of a task's "What it did without asking". */
export function didAloneLead(steps: number): string {
  return `Everything this task did without asking you, and why it did not ask. ${steps === 1 ? "1 step" : `${steps} steps`}.`;
}

function capital(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}
