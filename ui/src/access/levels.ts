// Which access levels a task or a project offers, which one is in force, and
// what the task's chip says (docs/specs/redesign-board.md, A1 and A2; ADR
// 0019). Pure: the chip, the menu and Settings > Access only draw this.

import { isEnded } from "../agents/status";
import type { AccessLevel, Policy, PolicyRule, SandboxCheck, SessionInfo } from "../lib/protocol";
import type { Here } from "./words";

/**
 * From the strictest: what `agents.start` and `agents.set_access` accept. The
 * core refuses Full access until AC5; the menu draws it apart once it does.
 */
export const LADDER: AccessLevel[] = ["ask_first", "edit_files", "work_alone"];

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

/**
 * The level that decides the calls: a ladder level that does not count asks
 * as Ask first, and so does any ladder level in the person's own folder,
 * where edits and commands always ask below Full access (ADR 0015).
 */
export function inForce(level: AccessLevel, counts: boolean, mode: SessionInfo["mode"] | null = null): AccessLevel {
  if (level === "ask_first" || level === "full_access") return level;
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

/**
 * The project's tasks that still run and follow its level, having none of
 * their own: a new level for new tasks reaches them too. A part counts with
 * its task, not on its own.
 */
export function followers(
  sessions: Pick<SessionInfo, "id" | "access" | "mode" | "status">[],
  isPart: (id: string) => boolean,
): number {
  return sessions.filter((s) => s.access === undefined && s.mode !== "research" && !isEnded(s.status) && !isPart(s.id))
    .length;
}
