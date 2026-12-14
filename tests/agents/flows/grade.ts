// Graders for `just routes` (Orca comparison A8): each looks at what a case
// came to (the route, the reply, the tasks it started), never at the steps
// the agent took to get there. A grader that passes a wrong result is worse
// than none, so each is checked against recorded traces, right and
// deliberately wrong ones (agents/evals/graders.jsonl, `--self-check`).

export type Route = "answer" | "task" | "ask_back" | "to_task";

export interface Case {
  id: string;
  project: "ios" | "backend" | "docs";
  /** Lines said first, in the same conversation; what they become does not count. */
  before?: string[];
  say: string;
  expect: Route;
  from?: string;
  /** Words the reply must not hold, any letter case (internal terms the person never needs, owner 2026-12-11). */
  without?: string[];
  /** Facts of the sample world the reply must state, as regular expressions, any letter case. */
  reply_has?: string[];
  /** How the reply's first sentence must start, as a regular expression, any letter case: the answer to a yes-or-no question comes first (owner 2026-12-14). */
  opens?: string;
  /** Why the runner cannot play it yet; it is skipped. */
  pending?: string;
}

/** One Coordinator line as the daemon sends it (`coordinator.message`). */
export interface Entry {
  id: number;
  kind: string;
  reply_to?: number;
  text?: string;
  task?: string;
}

/** What the Coordinator's lines for the person's line became. */
export function routeOf(lines: Entry[]): Route | null {
  if (lines.some((l) => l.kind === "started" || l.kind === "not_started" || l.kind === "proposed")) return "task";
  if (lines.some((l) => l.kind === "forwarded")) return "to_task";
  const reply = lines.find((l) => l.kind === "reply");
  if (!reply) return null;
  // A question back may end with examples: any sentence that asks counts,
  // but not the decisions a status lists under `## Needs you`.
  const own = (reply.text ?? "").replace(/^## Needs you\n[\s\S]*?(?=^## |(?![\s\S]))/m, "");
  return /\?(\s|$)/.test(own) ? "ask_back" : "answer";
}

/** What `lines` came to. */
export function traceOf(lines: Entry[]): Trace {
  return { route: routeOf(lines) ?? "none", reply: lines.find((l) => l.kind === "reply")?.text ?? "" };
}

/** What one play of a case came to. */
export interface Trace {
  route: Route | "none";
  /** The Coordinator's reply, when it gave one. */
  reply: string;
}

/** Why `trace` fails `c`, one line per grader that fails it; empty when it passes. */
export function grade(c: Case, trace: Trace): string[] {
  const why: string[] = [];
  if (trace.route !== c.expect) why.push(`expected ${c.expect}, got ${trace.route}`);
  const said = (c.without ?? []).filter((w) => new RegExp(`\\b${literal(w)}\\b`, "i").test(trace.reply));
  if (said.length > 0) why.push(`said ${said.join(", ")}`);
  const missing = (c.reply_has ?? []).filter((p) => !new RegExp(p, "i").test(trace.reply));
  if (missing.length > 0) why.push(`did not say ${missing.join(", ")}`);
  if (c.opens && trace.reply && !new RegExp(`^[\\s*_"\u201c\u00ab]*(?:${c.opens})`, "i").test(trace.reply)) {
    why.push(`did not open with ${c.opens}`);
  }
  const actor = trace.reply.match(MACHINERY);
  if (actor) why.push(`spoke of "${actor[1]}" as the one who acts`);
  return why;
}

/**
 * A sentence whose subject is Ovra's machinery ("The task will check...",
 * "This agent found..."): the Coordinator speaks as one colleague, its own
 * work as "I" and a task's finding by the task's title (owner 2026-12-14
 * found "The task will check..., what it looked at" strange). Every case
 * gets it, as the prompt says it for every reply.
 */
const MACHINERY =
  /^\s*(?:[-*]|\d+\.)?\s*(?:.*?[.!?:]\s+)?((?:the|this|that) (?:task|agent))\s+(?:will|is going to|has|had|did|does|found|finds|checked|checks|looked|looks|took|takes|says|said|shows|showed|asks|asked|fixed|made|wrote|ran|tried|saw)\b/im;

function literal(word: string): string {
  return word.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** The 95% Wilson score interval of `passed` out of `runs`, as fractions. */
function wilson(passed: number, runs: number, z = 1.96): [number, number] {
  if (runs === 0) return [0, 1];
  const p = passed / runs;
  const z2 = z * z;
  const mid = p + z2 / (2 * runs);
  const half = z * Math.sqrt((p * (1 - p) + z2 / (4 * runs)) / runs);
  const scale = 1 + z2 / runs;
  return [Math.max(0, (mid - half) / scale), Math.min(1, (mid + half) / scale)];
}

/** `passed/runs (lo–hi%)`. */
export function rate(passed: number, runs: number): string {
  const [lo, hi] = wilson(passed, runs);
  return `${passed}/${runs} (${Math.round(lo * 100)}–${Math.round(hi * 100)}%)`;
}

/** Recorded Coordinator lines and the verdict the graders must give them. */
export interface GraderCheck {
  name: string;
  case: Case;
  lines: Entry[];
  pass: boolean;
}

/** The checks whose verdict differs from the one recorded, each with why. */
export function selfCheck(checks: GraderCheck[]): string[] {
  const wrong: string[] = [];
  for (const k of checks) {
    const why = grade(k.case, traceOf(k.lines));
    if ((why.length === 0) !== k.pass) {
      wrong.push(`${k.name}: expected ${k.pass ? "pass" : "fail"}, got ${why.length === 0 ? "pass" : why.join("; ")}`);
    }
  }
  const known: Array<[number, number, number, number]> = [
    [8, 10, 0.49, 0.943],
    [0, 10, 0, 0.278],
    [10, 10, 0.722, 1],
  ];
  for (const [p, n, lo, hi] of known) {
    const [a, b] = wilson(p, n);
    if (Math.abs(a - lo) > 0.001 || Math.abs(b - hi) > 0.001) wrong.push(`wilson ${p}/${n}: got ${a}–${b}`);
  }
  return wrong;
}
