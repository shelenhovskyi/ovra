// "What it did without asking" for one task (docs/specs/redesign-board.md,
// A4): the calls of its sessions that a rule or its level let through, from
// the activity log, each with why it did not ask. Prefix rules are named so.
// The side's Activity tab shows them grouped by that reason, so it is said
// once, each call as a verb and its input on one line.

import { describe, shortWhen, toolLabel, when } from "../audit/describe";
import type { AuditEntry, PolicyRule } from "../lib/protocol";
import { ruleText } from "../policy/rules";

export type DidAlone = {
  seq: number;
  /** `14:35` today, with the day on another day. */
  at: string;
  /** The full local time, for the row's hover. */
  full: string;
  /** What it did, as a verb: Ran, Wrote, Read, Searched. */
  verb: string;
  input: string | null;
  why: string;
};

/** The core's name for a call its access level allowed (`policy/quiet.rs`, `QUIET_RULE`). */
const LEVEL_RULE = "quiet mode";
/** The core's name for a call Full access allowed (`policy/full.rs`, `FULL_ACCESS_RULE`): not a rule the person wrote. */
const FULL_RULE = "full access";

/** Claude's tools as what they did. */
const VERBS: Record<string, string> = {
  Bash: "Ran",
  BashOutput: "Read output",
  KillShell: "Stopped",
  Write: "Wrote",
  Edit: "Edited",
  MultiEdit: "Edited",
  NotebookEdit: "Edited",
  Read: "Read",
  Glob: "Searched",
  Grep: "Searched",
  LS: "Listed",
  WebFetch: "Fetched",
  WebSearch: "Searched web",
};

/** A call as a verb: `Ran` for Bash, the tool's own name for others. */
export function verbOf(tool: string): string {
  return VERBS[tool] ?? toolLabel(tool);
}

/**
 * Why a call did not ask, from the rule the core names (`Bash(cargo test)`,
 * `ReadFolder(/x)`, the level), looked up in the project's `rules` to tell a
 * prefix rule from an exact answer.
 */
function why(rule: string, rules: PolicyRule[]): string {
  if (rule === LEVEL_RULE) return "Its access level allows this";
  if (rule === FULL_RULE) return "Allowed by Full access";
  if (/^(ReadFolder|WriteFolder)\(/.test(rule)) return `Your folder rule: ${rule.replace(/^\w+\((.*)\)$/, "$1")}`;
  const named = rules.filter((r) => r.action === "auto" && ruleText(r) === rule);
  const prefix = named.find((r) => r.tool === "Bash" && r.match !== undefined && r.exact !== true);
  if (prefix && named.length === 1) return `Your prefix rule: anything that starts with ${prefix.match}`;
  if (named.length === 1 && named[0]?.from_approval) return `Your saved answer: ${named[0].match ?? rule}`;
  return `Your rule: ${rule}`;
}

/** The entries a rule or the level allowed, newest first, once each. */
export function didAlone(entries: AuditEntry[], rules: PolicyRule[] = [], nowMs: number = Date.now()): DidAlone[] {
  const seen = new Set<number>();
  return entries
    .filter((entry) => {
      const event = entry.event;
      if (seen.has(entry.seq) || event.kind !== "tool_decided" || !event.allowed || event.by.kind !== "policy")
        return false;
      seen.add(entry.seq);
      return true;
    })
    .sort((a, b) => b.seq - a.seq)
    .map((entry) => {
      const event = entry.event;
      const decided = event.kind === "tool_decided" ? event : null;
      const rule = decided?.by.kind === "policy" ? decided.by.rule : "";
      return {
        seq: entry.seq,
        at: shortWhen(entry.at_ms, nowMs),
        full: when(entry.at_ms),
        verb: verbOf(decided?.tool ?? ""),
        input: describe(entry).input,
        why: why(rule, rules),
      };
    });
}

/** The rows by why they did not ask, each reason once, in the order its newest row comes. */
export function byReason(rows: DidAlone[]): { why: string; rows: DidAlone[] }[] {
  const groups = new Map<string, DidAlone[]>();
  for (const row of rows) groups.set(row.why, [...(groups.get(row.why) ?? []), row]);
  return [...groups].map(([why, rows]) => ({ why, rows }));
}
