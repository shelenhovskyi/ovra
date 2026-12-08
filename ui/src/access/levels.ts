// Which access levels a task or a project offers, which one is in force, and
// what the task's chip says (docs/specs/redesign-board.md, A1 and A2; ADR
// 0019). Pure: the chip, the menu and Settings > Access only draw this.

import type { AccessLevel, Policy, PolicyRule, SandboxCheck, SessionInfo } from "../lib/protocol";
import type { Here } from "./words";

/**
 * The levels every menu offers, from the strictest, like Claude's own modes
 * (owner, 2026-12-08): Ask first, Auto and Bypass. Also what a core that does
 * not list its levels (from before `Policy.levels`) is taken to offer.
 */
export const MAIN: AccessLevel[] = ["ask_first", "auto", "bypass"];

/**
 * Edit files and Work alone: a core lists them only where a sandbox holds the
 * agents, and only Settings > Access offers them, folded under "Sandbox levels".
 */
export function sandboxOnly(level: AccessLevel): boolean {
  return level === "edit_files" || level === "work_alone";
}

/**
 * A level as it runs here: Edit files and Work alone where the core does not
 * list them (no sandbox holds the agents) run as Auto (ADR 0032), so they show
 * as Auto. The core says the same of the project's level for new tasks.
 */
export function asRun(level: AccessLevel, levels: AccessLevel[]): AccessLevel {
  return sandboxOnly(level) && levels.length > 0 && !levels.includes(level) ? "auto" : level;
}

/** Auto and Bypass: the task runs outside the sandbox, as the person. */
export function outside(level: AccessLevel): boolean {
  return level === "auto" || level === "bypass";
}

/** The level today's two switches make (`Policy.new_tasks` from an older core). */
export function levelOfSwitches(quiet: boolean, askCommands: boolean): AccessLevel {
  if (!quiet) return "ask_first";
  return askCommands ? "edit_files" : "work_alone";
}

/** The switches a level below Auto is stored as. */
export function switchesOf(level: AccessLevel): { quiet: boolean; askCommands: boolean } {
  return { quiet: level !== "ask_first", askCommands: level === "edit_files" };
}

/**
 * What a press in the access menu says yes to besides the level: running the
 * task's waiting requests, levels without a sandbox (`Policy.unsandboxed`),
 * and commands at Work alone without one (`Policy.unsandboxed_commands`).
 */
export type Choice = { runWaiting: boolean; optIn: boolean; commands: boolean };

/** The level new tasks of the project start with. */
export function newTasksLevel(policy: Policy): AccessLevel {
  if (policy.new_tasks) return policy.new_tasks;
  // Full access, stored by an older core without `auto`, is Auto.
  if (policy.full_access) return policy.bypass ? "bypass" : "auto";
  return levelOfSwitches(policy.quiet === true, policy.ask_commands === true);
}

/**
 * The levels a task's menu offers: the main three the core gives, and Edit
 * files or Work alone only while the task has it. A task in the person's own
 * folder edits and runs nothing without asking below Auto (ADR 0015), so it
 * offers Ask first and the levels above; a research task has no levels.
 */
export function offered(mode: SessionInfo["mode"] | null, levels: AccessLevel[], current?: AccessLevel): AccessLevel[] {
  if (mode === "research") return [];
  if (mode === "direct") return levels.filter((level) => level === "ask_first" || outside(level));
  return levels.filter((level) => !sandboxOnly(level) || level === current);
}

/**
 * Whether levels above Ask first decide anything: under a sandbox the core
 * trusts, or once the person said yes without one (`Policy.unsandboxed`).
 */
export function levelsCount(here: Here, unsandboxed: boolean): boolean {
  return here.sandbox || unsandboxed;
}

/**
 * The level that decides the calls: a ladder level that does not count asks
 * as Ask first, and so does any ladder level in the person's own folder,
 * where edits and commands always ask below Auto (ADR 0015).
 */
export function inForce(level: AccessLevel, counts: boolean, mode: SessionInfo["mode"] | null = null): AccessLevel {
  if (level === "ask_first" || outside(level)) return level;
  return counts && mode !== "direct" ? level : "ask_first";
}

/** The level a task's calls are decided by: its own, or the project's for new tasks. */
export function taskLevel(session: Pick<SessionInfo, "access">, project: AccessLevel): AccessLevel {
  return session.access ?? project;
}

/** Where this computer stands, from the setup check: `computer` names it in sentences. */
export function hereOf(check: SandboxCheck): Here {
  const mac = check.state === "unavailable" && /macOS sandbox/i.test(check.reason);
  return { sandbox: check.state === "available" && check.quiet, computer: mac ? "this Mac" : "this computer" };
}

/**
 * Where one task's agent runs: in a sandbox the core trusts only when this
 * computer has one and the task's own report says it runs in it with a
 * limited network (`policy/quiet.rs`, trusted); the computer's until it reports.
 */
export function taskHere(computer: Here, session: Pick<SessionInfo, "sandbox" | "sandbox_reported">): Here {
  if (!session.sandbox_reported && !session.sandbox) return computer;
  const contained = session.sandbox !== null && session.sandbox !== undefined && session.sandbox.network !== "open";
  return { ...computer, sandbox: computer.sandbox && contained };
}

/**
 * The mark beside a task's level: only what differs between its tasks. "No
 * sandbox" is the computer's, said once by the setup line and Setup check.
 */
export function taskMark(session: Pick<SessionInfo, "sandbox" | "sandbox_reported">): string | null {
  return riskMark(session) === "Network open" ? "Network open" : null;
}

/** How the task's agent runs when that is a risk: what Always allow warns of. */
export function riskMark(session: Pick<SessionInfo, "sandbox" | "sandbox_reported">): string | null {
  if (session.sandbox) return session.sandbox.network === "open" ? "Network open" : null;
  return session.sandbox_reported ? "No sandbox" : null;
}

const DAY = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "long" });

/** A saved answer as "Never asks about" lists it: exact unless a prefix rule, with its date. */
export type Saved = { rule: PolicyRule; index: number; text: string; prefix: boolean; since: string | null };

/**
 * The answers the person saved with "Always allow" (`from_approval` auto
 * rules), newest first. A Bash rule without `exact` is a prefix rule and is
 * named so everywhere (ROUND-3 rule 5).
 */
export function savedAnswers(rules: PolicyRule[]): Saved[] {
  return rules
    .flatMap((rule, index) =>
      rule.from_approval && rule.action === "auto"
        ? [
            {
              rule,
              index,
              text: rule.match ?? rule.tool,
              prefix: rule.tool === "Bash" && rule.match !== undefined && rule.exact !== true,
              // English only, as the whole UI: never the system's language.
              since: rule.added_ms === undefined ? null : DAY.format(rule.added_ms),
            },
          ]
        : [],
    )
    .sort((a, b) => (b.rule.added_ms ?? 0) - (a.rule.added_ms ?? 0));
}
