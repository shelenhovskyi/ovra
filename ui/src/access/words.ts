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
      return counts ? "Reads freely. Asks before every change." : "Asks before every change.";
    case "edit_files":
      return "Edits files in a separate copy. Asks before commands.";
    case "work_alone":
      // Without a sandbox, plain commands run only after the second press (AC6, `unsandboxed_commands`).
      if (here.sandbox) return "Edits and runs commands in a separate copy.";
      return commands
        ? "Edits and runs plain commands in a separate copy. Installs, network and deletes still ask."
        : "Edits in a separate copy and runs commands that only read. Other commands still ask.";
    case "full_access":
      // A full-access task starts outside the sandbox (AC5c); one raised while it runs leaves at its next start.
      return here.sandbox
        ? "Asks only about 3 things. Works as you, outside the sandbox."
        : "Asks only about 3 things. Works as you, on the whole computer.";
  }
}

/** The one grey line under the levels that never goes away (ROUND-2 rule 1). */
export function sandboxSentence(here: Here): string {
  return here.sandbox
    ? "Agents here run in a sandbox, kept to their folders and allowed sites."
    : `${capital(here.computer)} has no sandbox yet (a fence the system puts around an agent). Ovra checks what the agent names, but cannot contain what a command does once it runs.`;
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
        : `On ${here.computer} levels count only once you say so. The agent then edits files in a separate copy without asking; Ovra checks every path it names, and commands still ask.`;
    case "work_alone":
      return here.sandbox
        ? null
        : `On ${here.computer} nothing contains a command once it runs. A wrong or tricked command can reach beyond these folders.`;
    case "full_access":
      return `The agent can change or delete anything your account can and use the network, without asking. ${direct ? "It changes your project folder itself: there is no copy to discard." : "Discard cannot undo what it changes outside its copy."}${here.sandbox ? " A task leaves the sandbox from its next start, and the project's tools and hooks then run as you too." : ""}`;
  }
}

/** What still asks at Full access, said in the risk box. */
export const STILL_ASKS =
  "3 things still ask: keys and passwords, a git push or gh command, Ovra's own rules and folders you made stricter.";

/** Under a task at Full access: the folders whose stricter rules still ask, set in Settings > Access > Folders. */
export function stayLine(folders: string[]): string {
  const rules = folders.length === 1 ? "This folder rule still asks" : "These folder rules still ask";
  return `${rules}: ${folders.join(", ")}. Change ${folders.length === 1 ? "it" : "them"} in Settings > Access > Folders.`;
}

/** In the project's Full access box: a schedule never starts a task above Work alone (AC5). */
export const SCHEDULED = "Scheduled tasks run at Work alone.";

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

/** Under the project's risk box: a new default leaves running tasks at their own level. */
export const RUNNING_KEEP = "Tasks that are already running keep their level.";

/**
 * In Work alone's risk box without a sandbox, while its commands still ask:
 * the press is a project switch (ADR 0019, D2), so the box says how far it reaches.
 */
export function commandsReach(here: Here, project: string): string {
  return `Commands then run without asking for every task at Work alone in ${project} on ${here.computer}, running ones too. You can turn this off in Settings > Access.`;
}

/** In the risk box of a task: what the yes to levels without a sandbox changes beyond the task. */
export function optInReach(here: Here, project: string, newTasks: AccessLevel): string {
  return `Levels then count for every task in ${project} on ${here.computer}, each at its own level; new tasks start with ${LEVEL_NAMES[newTasks]}.`;
}

/** A task in the person's own folder: why it offers only Ask first and Full access. */
/** What the marks beside a task's level mean, in their tooltip. */
export const MARK_MEANS: Record<string, string> = {
  "No sandbox": "Nothing contains this task's commands once they run: they run as you.",
  "Network open": "Its sandbox lets commands reach any site.",
};

export const OWN_FOLDER =
  "This task works in your project folder, not in a copy, so its edits and commands always ask below Full access.";

/** The "Always asks, even with full access" list (round-1 section 5.3, with the ROUND-3 sentences). */
export const ALWAYS_ASKS: { title: string; line: string }[] = [
  {
    title: "Keys and passwords",
    line: "Files like .env, *.pem, ~/.ssh, the keychain, and the first use of a key you gave Ovra.",
  },
  {
    title: "Pushes and pull requests",
    line: "A git push command and any gh, hub or glab command.",
  },
  {
    title: "Ovra's own rules and the agent's own settings",
    line: "These settings, the activity log, .ovra/, the agent's settings and hooks, and folders you made stricter. No agent tool can change these. A command that names them, or moves or deletes a folder that holds them, always asks.",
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

/** Under that switch while off: the level that starts to count with it, when it is looser than Ask first. */
export function levelsWait(stored: AccessLevel): string | null {
  return stored === "ask_first" ? null : `New tasks would then start with ${LEVEL_NAMES[stored]}.`;
}

export function savedAnswersSwitch(here: Here, on: boolean, count: number): string {
  if (on)
    return `On. These run without asking. ${capital(here.computer)} has no sandbox, so nothing contains what they then do.`;
  const rules = count === 1 ? "The 1 saved answer below asks" : `The ${count} saved answers below ask`;
  // The risk is said before the press that turns it on (ADR 0019, D10).
  const risk = `Turned on, a saved command runs without asking, and nothing on ${here.computer} contains what it then does.`;
  return count === 0
    ? `Off. In tasks without a sandbox, Always allow first asks you to turn this on. ${risk}`
    : `Off. In tasks without a sandbox, ${rules.charAt(0).toLowerCase()}${rules.slice(1)} again until you turn this on; tasks in a sandbox that limits the network use them. ${risk}`;
}

/** The row in Settings > Access while Work alone runs plain commands without a sandbox; it only turns off there. */
export function commandsRow(here: Here): { title: string; line: string } {
  return {
    title: `Commands at Work alone on ${here.computer}`,
    line: "On. Plain commands run in a task's separate copy without asking; nothing contains what they then do. To turn it on again, choose Work alone.",
  };
}

/** Under the person's rules: who can change them; without a sandbox, only as far as Ovra's checks go. */
export function onlyYou(here: Here): string {
  return here.sandbox
    ? "Only you change these. No agent and no file in the project can."
    : `Only you change these in Ovra. On ${here.computer} this is a check on what the agent names.`;
}

/** The fixed last row of the folder list. */
export const EVERYTHING_ELSE = {
  title: "Everything else on this computer",
  line: "Open only while a task has full access.",
  level: "Asks first",
};

/**
 * The top of a task's "What it did without asking"; `cut` when the log gave
 * only its latest page, so "everything" would not be true.
 */
export function didAloneLead(steps: number, cut: boolean): string {
  const count = steps === 1 ? "1 step" : `${steps} steps`;
  return cut
    ? `The latest things this task did without asking you, and why it did not ask. ${count}; older ones are in the activity log.`
    : `Everything this task did without asking you, and why it did not ask. ${count}.`;
}

function capital(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}
