// Which access levels a task or a project offers, which one is in force, and
// what the task's chip says (docs/specs/redesign-board.md, A1 and A2; ADR
// 0019). Pure: the chip, the menu and Settings > Access only draw this.

import type { AccessLevel, Policy, PolicyRule, SandboxCheck, SessionInfo } from "../lib/protocol";
import type { Here } from "./words";

/** From the strictest; Full access is drawn apart, under a divider. */
export const LADDER: AccessLevel[] = ["ask_first", "edit_files", "work_alone"];

/** What `agents.start` and `agents.set_access` accept until the core says more (`Policy.levels`). */
const ACCEPTED: AccessLevel[] = LADDER;

/** The level today's two switches make (`Policy.new_tasks` from an older core). */
export function levelOfSwitches(quiet: boolean, askCommands: boolean): AccessLevel {
  if (!quiet) return "ask_first";
  return askCommands ? "edit_files" : "work_alone";
}

/** The switches a level below Full access is stored as. */
export function switchesOf(level: AccessLevel): { quiet: boolean; askCommands: boolean } {
  return { quiet: level !== "ask_first", askCommands: level === "edit_files" };
}

/** The level new tasks of the project start with. */
export function newTasksLevel(policy: Policy): AccessLevel {
  return policy.new_tasks ?? levelOfSwitches(policy.quiet === true, policy.ask_commands === true);
}

/** The levels the core accepts on this computer, in the order the menu shows them. */
export function accepted(policy: Policy | null): AccessLevel[] {
  const levels = (policy as { levels?: AccessLevel[] } | null)?.levels ?? ACCEPTED;
  return [...LADDER, "full_access"].filter((level) => levels.includes(level as AccessLevel)) as AccessLevel[];
}

/**
 * The levels a task's menu offers: a task in the person's own folder edits
 * and runs nothing without asking below Full access (ADR 0015), so it
 * offers Ask first and Full access only; a research task has no levels.
 */
export function offered(mode: SessionInfo["mode"] | null, levels: AccessLevel[]): AccessLevel[] {
  if (mode === "research") return [];
  if (mode === "direct") return levels.filter((level) => level === "ask_first" || level === "full_access");
  return levels;
}

/**
 * Whether levels above Ask first decide anything: under a sandbox the core
 * trusts, or once the person said yes without one (`Policy.unsandboxed`).
 */
export function levelsCount(here: Here, unsandboxed: boolean): boolean {
  return here.sandbox || unsandboxed;
}

/** The level that decides the calls: a ladder level that does not count asks as Ask first. */
export function inForce(level: AccessLevel, counts: boolean): AccessLevel {
  return counts || level === "ask_first" || level === "full_access" ? level : "ask_first";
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

/** The old risk marks of the approval box, now beside the level: how the task's agent runs. */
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
