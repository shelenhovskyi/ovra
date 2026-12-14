// The Summary at the top of a task's review (docs/specs/redesign-board.md,
// R2): What was done, Checked, Left for you. "Checked" lists real commands
// with their results (ROUND-2 rule 5): the project's check before review,
// then the check commands the agent ran, found in its transcript (plan item
// R3 later has the core keep them). Commands come from the agent: shown as
// plain text, never as markup.

import { reportOf } from "../agents/report";
import { clean, sessionSummary } from "../agents/summary";
import type { AgentMessage, ReviewItem, SessionId } from "../lib/protocol";

export type CheckResult = "passed" | "failed" | "running" | "not_run" | "asks";

/** Where a check's output comes from: the core's log of the project's check, or the agent's own tool result. */
export type CheckOutput = { item: ReviewItem["id"] } | { text: string };

/** A failed row always carries its output: why it failed is what the person reads it for. */
export type CheckRow = CheckRowBase &
  ({ result: "failed"; output: CheckOutput } | { result: Exclude<CheckResult, "failed">; output: CheckOutput | null });

type CheckRowBase = {
  command: string;
  /** What ran, in a few words, for a command the agent gave no description: "flutter test". */
  ran: string;
  /** What the command does in the agent's words (its description), shown instead of the command; null when it gave none. */
  about: string | null;
  /** The result in words: "Passed", "Failed: 2 tests", "Not run: no sandbox". */
  text: string;
  /** The project's own check (Ovra ran it), not one the agent ran. */
  project: boolean;
  /** The item whose check waits for the person to let `command` run (`asks`). */
  item?: ReviewItem["id"];
};

export type ReviewSummary = {
  /** What the agent says it did (its summary line, else its last words); null when it said nothing. */
  done: string | null;
  checks: CheckRow[];
  /** How the agent says it checked its work, in its own words (the result first, above Ovra's rows); null when it did not say. */
  checked: string | null;
  /** What the agent says is left; null when it did not say. */
  left: string | null;
};

/** Words in a command that make it a check: tests, linters, type checks, builds. */
const CHECK =
  /(^|[\s/:'"-])(test|tests|check|lint|clippy|nextest|vitest|jest|pytest|mocha|tsc|typecheck|eslint|biome|mypy|ruff|vet|e2e|build|xcodebuild|swiftlint)($|[\s:'"])/i;

/** Programs that only look around: a check word in their arguments ("grep -v Tests") is not a check. */
const LOOKS = new Set([
  "cd",
  "ls",
  "cat",
  "head",
  "tail",
  "grep",
  "rg",
  "find",
  "fd",
  "echo",
  "printf",
  "sed",
  "awk",
  "wc",
  "sort",
  "uniq",
  "less",
  "pwd",
  "which",
  "tree",
  "xargs",
  "pgrep",
  "ps",
  "mkdir",
  "touch",
  "stat",
  "du",
  "file",
  "jq",
  "kill",
  "pkill",
  "sleep",
  "date",
]);

/** A shell command's steps, split at `&&`, `||`, `;`, `|` and new lines. */
const steps = (command: string): string[] => command.split(/&&|\|\||;|\||\n/).filter((step) => step.trim());

/** Whether a shell command runs a check: one of its steps starts with a check word in its first words. */
export function isCheck(command: string): boolean {
  return steps(command).some(isCheckStep);
}

function isCheckStep(step: string): boolean {
  const words = step
    .trim()
    .split(/\s+/)
    .filter((w) => !/^[A-Za-z_][A-Za-z0-9_]*=/.test(w));
  const program = (words[0] ?? "").split("/").pop() ?? "";
  if (!program || LOOKS.has(program)) return false;
  return CHECK.test(words.slice(0, 4).join(" "));
}

/** Programs that run another one: the words after them say what ran. */
const RUNNERS = new Set([
  "fvm",
  "npx",
  "pnpm",
  "yarn",
  "npm",
  "bunx",
  "uv",
  "poetry",
  "bundle",
  "exec",
  "run",
  "time",
  "env",
  "nice",
  "sudo",
  "python3",
  "python",
  "-m",
]);

/**
 * What a check command ran, in a few words: its first check step's program
 * and what it was asked to do, without runners, paths and flags
 * (`fvm flutter test test/a.dart 2>&1 | head` is "flutter test").
 */
export function ranWords(command: string): string {
  const step = steps(command).find(isCheckStep) ?? steps(command)[0] ?? command;
  const words = step
    .trim()
    .split(/\s+/)
    .filter((w) => !/^[A-Za-z_][A-Za-z0-9_]*=/.test(w));
  while (words.length > 1 && RUNNERS.has(words[0] ?? "")) words.shift();
  const out: string[] = [];
  for (const w of words) {
    if (out.length > 0 && (/^[-<>&$'"(]|\d>/.test(w) || /[/.]/.test(w))) break;
    out.push((w.split("/").pop() ?? w).replace(/['"]/g, ""));
    if (out.length === 3) break;
  }
  return out.join(" ");
}

/** The agent's last words as a short plain paragraph, when it wrote no summary lines. */
function lastWords(messages: readonly AgentMessage[]): string | null {
  const text = reportOf(messages)?.trim();
  if (!text) return null;
  const first = text.split(/\n\s*\n/)[0]?.trim() ?? "";
  return first ? clean(first) : null;
}

/** How long a line of the agent's summary may get in the Summary. */
const LONG = 900;

/** At most this many of the agent's own commands, the latest ones. */
const MAX_RUN = 6;

const WORDS: Record<CheckResult, string> = {
  passed: "Passed",
  failed: "Failed",
  running: "Running",
  not_run: "Not run",
  asks: "Waits for you",
};

function projectCheck(item: ReviewItem): CheckRow | null {
  const check = item.check;
  if (!check) return null;
  let text = WORDS[check.state];
  if (check.detail && (check.state === "failed" || check.state === "not_run")) text += `: ${check.detail}`;
  if (check.stale && check.state !== "running") text += ", on earlier files";
  if (check.slow) text += ` · ${took(check.slow.took_secs)}, usually ${took(check.slow.usual_secs)}`;
  const base = { command: check.command, ran: ranWords(check.command), about: null, text, project: true };
  if (check.state === "failed") return { ...base, result: "failed", output: { item: item.id } };
  // A check that could not run says why in its output (the runner's own words).
  const output = check.state === "not_run" ? { item: item.id } : null;
  const row: CheckRow = { ...base, result: check.state, output };
  return check.state === "asks" ? { ...row, item: item.id } : row;
}

/** What a row says first when the same check ran in several parts: the one that needs the person most. */
const FIRST: readonly CheckResult[] = ["failed", "asks", "running", "not_run", "passed"];

/** The project's check once per command: the parts of a split task each run it in their own copy. */
function oneEach(rows: readonly CheckRow[]): CheckRow[] {
  const out = new Map<string, CheckRow>();
  for (const row of rows) {
    const was = out.get(row.command);
    if (!was || FIRST.indexOf(row.result) < FIRST.indexOf(was.result)) out.set(row.command, row);
  }
  return [...out.values()];
}

/** `40 s`, `2 min`, `1 h 5 min`: how long a check took. */
function took(secs: number): string {
  if (secs < 60) return `${secs} s`;
  const min = Math.round(secs / 60);
  return min < 60 ? `${min} min` : `${Math.floor(min / 60)} h${min % 60 ? ` ${min % 60} min` : ""}`;
}

/** A shell call's description, the agent's words for what it runs. */
function about(input: unknown): string | null {
  if (typeof input !== "object" || input === null || !("description" in input)) return null;
  const text = typeof input.description === "string" ? input.description.trim() : "";
  return text ? text.charAt(0).toUpperCase() + text.slice(1) : null;
}

/** The check commands the agent ran, each with the result of its last run, oldest first. */
export function checksRun(messages: readonly AgentMessage[]): CheckRow[] {
  const results = new Map<string, { failed: boolean; output: string }>();
  for (const m of messages)
    if (m.kind === "tool_result") results.set(m.tool_use_id, { failed: m.is_error, output: m.output });
  const last = new Map<string, CheckRow>();
  for (const m of messages) {
    if (m.kind !== "tool_use" || m.call?.kind !== "execute") continue;
    const command = m.call.command?.trim();
    if (!command || !isCheck(command)) continue;
    const got = results.get(m.id);
    const failed = got?.failed;
    // A failure says nothing of the check when other steps ran after it
    // (`pytest; cd $d && rm -rf $d`): the agent's own Checked line tells.
    if (failed && !isCheckStep(steps(command).at(-1) ?? "")) continue;
    const base = { command, ran: ranWords(command), about: about(m.input), project: false };
    // The latest run of a command is the one that counts; it moves to the end.
    last.delete(command);
    last.set(
      command,
      got === undefined
        ? { ...base, result: "running", text: WORDS.running, output: null }
        : got.failed
          ? { ...base, result: "failed", text: WORDS.failed, output: { text: got.output } }
          : { ...base, result: "passed", text: WORDS.passed, output: null },
    );
  }
  return [...last.values()].slice(-MAX_RUN);
}

/**
 * The summary of a task's `items` (one per repository, or one per part of a
 * split task) from each one's agent: its words and the checks in its transcript.
 */
export function reviewSummary(
  items: readonly ReviewItem[],
  transcript: (session: SessionId) => readonly AgentMessage[],
): ReviewSummary {
  const sessions = [...new Set(items.map((i) => i.session))];
  // The Summary has room: the agent's lines whole, up to a long paragraph each.
  const said =
    items.map((item) => sessionSummary(item, transcript(item.session), LONG)).find((s) => s !== null) ?? null;
  const own = oneEach(items.map(projectCheck).filter((c): c is CheckRow => c !== null));
  const ran = sessions
    .flatMap((s) => checksRun(transcript(s)))
    .filter(
      (c, at, all) => !own.some((o) => o.command === c.command) && all.findIndex((d) => d.command === c.command) === at,
    );
  const plain = items.map((i) => i.summary?.trim()).find((s) => s);
  const checks = [...own, ...ran];
  const first = sessions[0];
  const done =
    said?.done ?? (plain ? clean(plain) : null) ?? (first === undefined ? null : lastWords(transcript(first)));
  return {
    // Agents often start the line in lower case ("added a test"): here it opens a block.
    done: done && done.charAt(0).toUpperCase() + done.slice(1),
    checks,
    // The agent's words say the result ("tests the same as before"); the rows say what ran.
    checked: said?.checked ? said.checked.charAt(0).toUpperCase() + said.checked.slice(1) : null,
    left: said?.left ?? null,
  };
}
