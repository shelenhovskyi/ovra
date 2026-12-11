// What an agent's settings request (docs/specs/settings-requests.md) says, line by line in
// Settings' words, which lines loosen security, and how the person's Apply makes them: with the
// same core methods Settings calls, as the person, in order, stopping at the first refusal.

import { type Here, LEVEL_NAMES, riskSentence } from "../access/words";
import { EFFORT_NAMES, MODEL_NAMES } from "../levels/words";
import type { AccessLevel, AgreedTool, PolicyRule, SessionInfo } from "../lib/protocol";
import type { SettingsChange } from "../lib/protocol/board";
import { CoreError, type Transport } from "../lib/transport";
import { ProjectPolicy } from "../policy/policy.svelte";
import { ruleLabel } from "../policy/rules";
import { addServer } from "../servers/config";

/** One change as the card shows it; `risk` is said in red under a change that loosens security. */
export type ChangeLine = {
  text: string;
  risk: string | null;
  /** What the agent reads for it once applied, when not `text`. */
  answer?: string;
};

const OUTSIDE: AccessLevel[] = ["auto", "bypass"];
const ORDER: AccessLevel[] = ["ask_first", "edit_files", "work_alone", "auto", "bypass"];

function looser(level: AccessLevel, than: AccessLevel | null | undefined): boolean {
  return ORDER.indexOf(level) > ORDER.indexOf(than ?? "ask_first");
}

/** What the card knows of now: the asking task, and the project's level for new tasks. */
export type Now = { session: Pick<SessionInfo, "access">; newTasks: AccessLevel | null; here: Here };

/** A settings request in one line, for a list row: its first change, and how many more. */
export function requestTitle(changes: readonly SettingsChange[], now: Now): string {
  const [first, ...rest] = changes.map((change) => describe(change, now).text);
  if (first === undefined) return "";
  return rest.length === 0 ? first : `${first} and ${rest.length} more`;
}

/** What allowing a site for the whole project risks. */
export const WIDE_RISK = "Commands in every task of this project can then reach it.";
/** How a site for the asking task's browser alone is said: its Applied answer has no Undo. */
export const IN_BROWSER = "in this task's browser";

/**
 * A change in Settings' words, with the risk sentence when it loosens security. A site goes to
 * the asking task's browser alone unless its commands need it or `wide` (owner's Mac check,
 * 2026-12-06): for a browser's site the whole project's list is the card's second choice.
 */
export function describe(change: SettingsChange, now: Now, wide = false): ChangeLine {
  switch (change.key) {
    case "task_access":
      return {
        // From what to what: an agent may ask for a level below the one the task has (seen in
        // real runs, where it hoped a lower level would unlock a folder), and only both names show it.
        text: `This task's access: ${now.session.access && now.session.access !== change.level ? `${LEVEL_NAMES[now.session.access]} → ` : ""}${LEVEL_NAMES[change.level]}`,
        risk: looser(change.level, now.session.access) ? levelRisk(change.level, now.here) : null,
      };
    case "new_tasks_access":
      return {
        text: `Access of new tasks: ${LEVEL_NAMES[change.level]}`,
        risk: looser(change.level, now.newTasks) ? levelRisk(change.level, now.here) : null,
      };
    case "rule":
      return {
        text: `Rule: ${ruleLabel(change.rule)}`,
        risk: change.rule.action === "auto" ? "Calls this rule names then run without asking." : null,
      };
    case "site": {
      const site = change.site.port === undefined ? change.site.host : `${change.site.host}:${change.site.port}`;
      return wide || change.commands
        ? { text: `Network: allow ${site}`, risk: WIDE_RISK }
        : { text: `Network: allow ${site} ${IN_BROWSER}`, risk: null };
    }
    case "model":
      return { text: `This task's model: ${MODEL_NAMES[change.model]}`, risk: null };
    case "effort":
      return { text: `This task's effort: ${EFFORT_NAMES[change.effort]}`, risk: null };
    case "agent_limit":
      return { text: `Agents at once: ${change.limit}`, risk: null };
    case "server": {
      const { name, command, cwd, port } = change.server;
      const where = cwd ? ` in ${cwd}` : "";
      return {
        text: `Dev server ${name}: ${command.map(shown).join(" ")}${where}, port ${port}`,
        risk: "Ovra runs this command each time the server starts.",
      };
    }
    case "personal_skill": {
      const about = skillDescription(change.text);
      return {
        text: `Save skill ${change.name} for all your projects${about ? `: ${about}` : ""}`,
        risk: "Your Claude loads it in every project, outside Ovra too.",
        answer: `Saved skill ${change.name} in your own Claude folder`,
      };
    }
    case "folder":
      return change.write
        ? { text: `Let this task change ${change.path}`, risk: "Its commands can then change and delete files there." }
        : { text: `Let this task read ${change.path}`, risk: null };
    case "ovra_tool":
      return { text: AGREED_TOOLS[change.name], risk: "Its app then runs as you, outside the sandbox." };
    case "push_branch":
      return {
        text: "Push its agents' own branches without asking",
        risk: "Pushed code runs in the repository's CI, with its secrets.",
      };
    case "once":
      // The answer is the person's approval of that exact action, which Claude's auto mode takes
      // as their intent (ADR 0032); the core sends only one line of ASCII without a backtick. The
      // card says the step in plain words; the command itself is under its Details.
      return {
        text: onceTitle(change),
        risk: onceWhy(change.reason),
        answer: `I approve this exact action: \`${change.action}\``,
      };
  }
}

/** The `description:` of a `SKILL.md` header, when it is one plain line (the only kind the core lets through). */
export function skillDescription(text: string): string | null {
  const header = /^---\n([\s\S]*?)\n---/.exec(text)?.[1] ?? "";
  const line = /^description:[ \t]*(.*)$/m.exec(header)?.[1]?.trim() ?? "";
  if (/^[|>[{&*!%@`]/.test(line)) return null;
  return line.replace(/^(["'])(.*)\1$/, "$2").trim() || null;
}

/** Where a personal skill is saved, relative to the account's own Claude folder. */
function skillPath(name: string): string {
  return `skills/${name}/SKILL.md`;
}

type Once = Extract<SettingsChange, { key: "once" }>;

/** A stopped step in plain words: the agent's own one-line description of it, else what kind of step it is. */
export function onceTitle(change: Pick<Once, "action" | "summary">): string {
  if (change.summary?.trim()) return change.summary.trim();
  // One of Ovra's own tools comes by its name, with what it acts on (`mcp__ovra__spawn_agent {...}`).
  const own = /^mcp__ovra__(\w+)/.exec(change.action)?.[1];
  if (own) return OVRA_STEPS[own] ?? `Use ${own.replaceAll("_", " ")}`;
  // Any tool but a command comes as its name and input (`WebFetch {...}`).
  const tool = /^([A-Z]\w*) \{/.exec(change.action);
  return tool ? `Use ${tool[1]}` : "Run a command";
}

/** Ovra's own tools Claude's check judges, as the step they take. */
const OVRA_STEPS: Record<string, string> = {
  spawn_agent: "Start a part of this task",
  send_message: "Message a part of this task",
  message_task: "Message another task",
  settle_review: "Keep or discard parts' work",
  start_task: "Start a task in another project",
  clean_up_copies: "Clean up task copies",
};

/** The rule "Always allow" saves for one of Ovra's tools the person may always allow (`tool` of a stopped call). */
export function alwaysRule(tool: string): PolicyRule {
  return { tool, action: "auto", from_approval: true };
}

/**
 * Claude's check names why it stopped a step with a tag such as "[Undermining Oversight]", which
 * tells a person nothing (owner, 2026-12-09): each kind in plain words, by the words it holds.
 */
const REASONS: [RegExp, string][] = [
  [/oversight|monitor|audit|logging/i, "it could get around the checks that watch what agents do"],
  [/exfil|leak|data/i, "it could send your data off this computer"],
  [/credential|secret|token|password|\bkeys?\b/i, "it touches passwords or keys"],
  [/destruct|delet|irreversib|wipe/i, "it could delete things that cannot be brought back"],
  [/force.?push|\bgit\b/i, "it could overwrite work in git"],
  [/deploy|production|\bprod\b/i, "it could change a live service"],
  [/expos|tunnel|reverse shell|public/i, "it could open this computer to others"],
  [/external|untrusted|download|remote code|\brce\b/i, "it runs code from outside the project"],
  [/permission|security|weaken|sandbox|persist/i, "it could change how much agents may do"],
];

/** Why Claude's check stopped a step, in plain words, and what an answer does. */
export function onceWhy(reason: string): string {
  const tag = /^\s*\[([^\]]+)\]\s*/.exec(reason);
  const rest = tag ? reason.slice(tag[0].length).trim() : reason.trim();
  const plain = tag ? (REASONS.find(([words]) => words.test(tag[1] ?? ""))?.[1] ?? "it looked risky") : rest;
  const why = plain
    ? `Claude's safety check paused it: ${plain.replace(/[.\s]+$/, "")}.`
    : "Claude's safety check paused it.";
  return `${why} Either way, the task goes on.`;
}

/** What a stopped task is told as it goes on, when the person said no to the step Claude's check stopped. */
export const SKIP_ONCE = "Don't run that step. Go on without it.";

/**
 * Whether a paired phone may apply `change` (ADR 0014, amendment 2026-12-07): what loosens a task a
 * little and is taken back at the computer. Never Bypass (but with `changeAccess`, the
 * person's "Change access from the phone"), a project's rules, its level
 * for new tasks, its network list, a dev server or a call Claude's check stopped. The core checks it too.
 */
export function phoneApplies(change: SettingsChange, changeAccess = false): boolean {
  switch (change.key) {
    case "task_access":
      return changeAccess || change.level !== "bypass";
    case "site":
      return !change.commands;
    case "model":
    case "effort":
    case "agent_limit":
    case "folder":
    case "ovra_tool":
    case "push_branch":
      return true;
    default:
      return false;
  }
}

/** What an agreed Ovra tool then does without asking. */
const AGREED_TOOLS: Record<AgreedTool, string> = {
  simulator_install: "Install its build in the simulator without asking",
  simulator_launch: "Launch its build in the simulator without asking",
};

/** An argument as it runs: quoted when a space or a character outside ASCII could blur where it ends. */
function shown(arg: string): string {
  return /^[\x21-\x7e]+$/.test(arg) ? arg : JSON.stringify(arg);
}

/** What a looser level risks, as its access menu says it. */
function levelRisk(level: AccessLevel, here: Here): string {
  return riskSentence(level, here, true) ?? "The agent then does more without asking.";
}

/** Makes `changes` as the person, in order; throws at the first refusal, with how many were made. Sites go to the task's browser alone unless `wide`. */
export async function apply(
  transport: Transport,
  session: SessionInfo,
  changes: SettingsChange[],
  wide = false,
): Promise<void> {
  let policy: ProjectPolicy | null = null;
  const projectPolicy = async (): Promise<ProjectPolicy> => {
    if (!policy) {
      policy = new ProjectPolicy(transport);
      await policy.show(session.project);
    }
    return policy;
  };
  let made = 0;
  try {
    for (const change of changes) {
      await applyOne(transport, session, change, projectPolicy, wide);
      made++;
    }
  } catch (err) {
    throw new AppliedSome(made, err);
  } finally {
    (policy as ProjectPolicy | null)?.dispose();
  }
}

async function applyOne(
  transport: Transport,
  session: SessionInfo,
  change: SettingsChange,
  projectPolicy: () => Promise<ProjectPolicy>,
  wide: boolean,
): Promise<void> {
  const level = { model: session.model, effort: session.effort, context: session.context_size };
  switch (change.key) {
    case "task_access":
      await transport.call({ method: "agents.set_access", params: { session: session.id, level: change.level } });
      return;
    case "new_tasks_access":
      if (OUTSIDE.includes(change.level)) throw new Error("Auto and Bypass for new tasks are set in Settings.");
      await (await projectPolicy()).setNewTasks(change.level);
      return;
    case "rule": {
      const policy = await projectPolicy();
      const rules = policy.rules;
      if (!rules) throw new Error("The policy is not read yet.");
      await policy.save([...rules, change.rule], rules);
      return;
    }
    case "site": {
      if (!wide && !change.commands) {
        await transport.call({ method: "browser.allow_site", params: { session: session.id, site: change.site } });
        return;
      }
      const now = await transport.call({ method: "netproxy.get_allowlist", params: { project: session.project } });
      const hosts = now.data.project.hosts;
      const site = change.site;
      if (hosts.some((h) => h.host === site.host && h.port === site.port)) return;
      await transport.call({
        method: "netproxy.set_allowlist",
        params: { project: session.project, allowlist: { hosts: [...hosts, site] } },
      });
      return;
    }
    case "model":
      await transport.call({
        method: "agents.set_level",
        params: { session: session.id, level: { ...level, model: change.model } },
      });
      return;
    case "effort":
      await transport.call({
        method: "agents.set_level",
        params: { session: session.id, level: { ...level, effort: change.effort } },
      });
      return;
    case "agent_limit":
      await transport.call({ method: "agents.set_limit", params: { limit: change.limit } });
      return;
    case "server":
      // Into the project's own file, as the Servers form adds one; the
      // project's workers see it too (`docs/specs/settings-requests.md`).
      await addServer(transport, session.project, change.server);
      return;
    case "personal_skill":
      await saveSkill(transport, session.project, change.name, change.text);
      return;
    case "folder":
      await transport.call({
        method: "agents.grant",
        params: { session: session.id, path: change.path, write: change.write ?? false },
      });
      return;
    case "ovra_tool":
    case "push_branch":
      await transport.call({ method: "agents.agree", params: { session: session.id, item: change } });
      return;
    case "once":
      // Nothing to change: the answer itself lets it run.
      return;
  }
}

/**
 * Writes the skill into the project's Claude account folder as Skills and instructions' Personal
 * level does, only as a new one: a skill already there is never replaced from a card (the core
 * refuses it), so an agent cannot change one the person wrote.
 */
async function saveSkill(transport: Transport, project: string, name: string, text: string): Promise<void> {
  await transport.call({
    method: "catalog.write_personal",
    params: { project, path: skillPath(name), text, expected_mtime_ms: null, create: true },
  });
}

/** Apply stopped: `made` changes went in before the core refused the next, for this message. */
export class AppliedSome extends Error {
  constructor(
    readonly made: number,
    refused: unknown,
  ) {
    super(
      refused instanceof CoreError
        ? refused.error.message
        : refused instanceof Error
          ? refused.message
          : String(refused),
    );
  }
}

/** The answer the agent reads once the changes are made: only this one starts with "Applied:". */
export function appliedAnswer(lines: ChangeLine[]): string {
  return `Applied: ${lines.map((l) => l.answer ?? l.text).join("; ")}.`;
}

export const NOT_APPLIED = "Not applied.";
