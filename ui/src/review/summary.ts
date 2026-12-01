// The Summary at the top of a task's review (docs/specs/redesign-board.md,
// R2): What was done, Checked, Left for you. "Checked" lists real commands
// with their results (ROUND-2 rule 5): the project's check before review,
// then the check commands the agent ran, found in its transcript (plan item
// R3 later has the core keep them). Commands come from the agent: shown as
// plain text, never as markup.

import { sessionSummary } from "../agents/summary";
import type { AgentMessage, ReviewItem } from "../lib/protocol";

export type CheckResult = "passed" | "failed" | "running" | "not_run";

export type CheckRow = {
  command: string;
  result: CheckResult;
  /** The result in words: "Passed", "Failed: 2 tests", "Not run: no sandbox". */
  text: string;
  /** The project's own check (Ovra ran it), not one the agent ran. */
  project: boolean;
};

export type ReviewSummary = {
  /** What the agent says it did; null when it did not say. */
  done: string | null;
  checks: CheckRow[];
  /** How the agent says it checked its work, in its own words; null when it did not say. */
  checked: string | null;
  /** What the agent says is left; null when it did not say. */
  left: string | null;
};

/** Words in a command that make it a check: tests, linters, type checks, builds. */
const CHECK =
  /(^|[\s/:'"-])(test|tests|check|lint|clippy|nextest|vitest|jest|pytest|mocha|tsc|typecheck|eslint|biome|mypy|ruff|vet|e2e|build)($|[\s:'"])/i;

/** At most this many of the agent's own commands, the latest ones. */
const MAX_RUN = 6;

const WORDS: Record<CheckResult, string> = {
  passed: "Passed",
  failed: "Failed",
  running: "Running",
  not_run: "Not run",
};

function projectCheck(item: ReviewItem): CheckRow | null {
  const check = item.check;
  if (!check) return null;
  let text = WORDS[check.state];
  if (check.detail && (check.state === "failed" || check.state === "not_run")) text += `: ${check.detail}`;
  if (check.stale && check.state !== "running") text += ", on earlier files";
  return { command: check.command, result: check.state, text, project: true };
}

/** The check commands the agent ran, each with the result of its last run, oldest first. */
export function checksRun(messages: readonly AgentMessage[]): CheckRow[] {
  const results = new Map<string, boolean>();
  for (const m of messages) if (m.kind === "tool_result") results.set(m.tool_use_id, m.is_error);
  const last = new Map<string, CheckRow>();
  for (const m of messages) {
    if (m.kind !== "tool_use" || m.call?.kind !== "execute") continue;
    const command = m.call.command?.trim();
    if (!command || !CHECK.test(command)) continue;
    const failed = results.get(m.id);
    const result: CheckResult = failed === undefined ? "running" : failed ? "failed" : "passed";
    // The latest run of a command is the one that counts; it moves to the end.
    last.delete(command);
    last.set(command, { command, result, text: WORDS[result], project: false });
  }
  return [...last.values()].slice(-MAX_RUN);
}

/** The summary of a task's `items` (one per repository) from the agent's words and transcript. */
export function reviewSummary(items: readonly ReviewItem[], messages: readonly AgentMessage[]): ReviewSummary {
  const said = items.map((item) => sessionSummary(item, messages)).find((s) => s !== null) ?? null;
  const own = items.map(projectCheck).filter((c): c is CheckRow => c !== null);
  const ran = checksRun(messages).filter((c) => !own.some((o) => o.command === c.command));
  const plain = items.map((i) => i.summary?.trim()).find((s) => s);
  return {
    done: said?.done ?? plain ?? null,
    checks: [...own, ...ran],
    checked: said?.checked ?? null,
    left: said?.left ?? null,
  };
}
