// Typical asks against the Coordinator's role prompt: does each become an
// answer, a task or a question back, as it should (agents/evals/routes.jsonl,
// docs/specs/task-numbers.md)? Run it after each change to a role prompt.
//
//   node tests/agents/flows/routes.ts [--only id,id] [--cases file] [--runs n] [--own-login] [--out dir]
//   node tests/agents/flows/routes.ts --self-check
//
// Each case is graded by what it came to (grade.ts): the route, words the
// reply must not hold, facts of the sample world it must state. A model
// answers differently each time, so `--runs n` plays every case n times and
// gives each case and the whole its pass rate with a 95% Wilson interval:
// compare two prompts by whether their intervals overlap, not by one run.
// `--self-check` grades recorded traces, right and deliberately wrong ones
// (agents/evals/graders.jsonl), without the daemon or a key.
//
// The sample projects of the real-flow runs (fixtures.ts), the headless
// daemon with the real `claude`, and nothing but the protocol: no browser.
// The key: OVRA_TEST_API_KEY (or ANTHROPIC_API_KEY), or `--own-login` to
// run with the signed-in `claude` of this computer (its plan's limits).
// A started task is stopped at once; each case starts a new conversation.
import { type ChildProcess, spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { makeWorld, type World } from "./fixtures.ts";
import { type Case, type Entry, type GraderCheck, grade, rate, routeOf, selfCheck, traceOf } from "./grade.ts";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../../..");

function readLines<T>(file: string): T[] {
  return readFileSync(file, "utf8")
    .split("\n")
    .filter((l) => l.trim())
    .map((l) => JSON.parse(l) as T);
}

function args() {
  const a = process.argv.slice(2);
  const get = (name: string) => {
    const i = a.indexOf(`--${name}`);
    return i >= 0 ? a[i + 1] : undefined;
  };
  const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
  return {
    only: (get("only") ?? "").split(",").filter(Boolean),
    cases: resolve(get("cases") ?? join(root, "agents", "evals", "routes.jsonl")),
    ownLogin: a.includes("--own-login"),
    out: resolve(get("out") ?? join(root, "target", "routes", stamp)),
    minutes: Number(get("minutes") ?? 4),
    runs: Math.max(1, Number(get("runs") ?? 1)),
    selfCheck: a.includes("--self-check"),
  };
}

function env(world: World, ownLogin: boolean): NodeJS.ProcessEnv {
  const e: NodeJS.ProcessEnv = { PATH: process.env.PATH, LANG: "C.UTF-8", TERM: "xterm-256color" };
  if (ownLogin) {
    e.HOME = process.env.HOME;
  } else {
    const key = process.env.OVRA_TEST_API_KEY ?? process.env.ANTHROPIC_API_KEY;
    if (!key) throw new Error("set OVRA_TEST_API_KEY, or pass --own-login");
    e.HOME = world.home;
    e.ANTHROPIC_API_KEY = key;
  }
  for (const name of ["HTTPS_PROXY", "HTTP_PROXY", "NO_PROXY", "SSL_CERT_FILE", "NODE_EXTRA_CA_CERTS"]) {
    if (process.env[name]) e[name] = process.env[name];
  }
  return e;
}

class Daemon {
  private next = 1;
  private waiting = new Map<number, (v: unknown) => void>();
  /** Coordinator lines by project, as they arrive. */
  lines = new Map<string, Entry[]>();
  readonly proc: ChildProcess;
  private ws: WebSocket;
  private constructor(proc: ChildProcess, ws: WebSocket) {
    this.proc = proc;
    this.ws = ws;
    ws.addEventListener("message", (e) => {
      const frame = JSON.parse(String(e.data));
      if (typeof frame.id === "number" && this.waiting.has(frame.id)) {
        const r = frame.result ?? { error: frame.error };
        this.waiting.get(frame.id)?.(r && typeof r === "object" && "data" in r ? r.data : r);
        this.waiting.delete(frame.id);
        return;
      }
      const ev = frame.event;
      if (ev?.type === "coordinator.message" && ev.data?.entry) {
        const all = this.lines.get(ev.data.project) ?? [];
        all.push(ev.data.entry);
        this.lines.set(ev.data.project, all);
      }
    });
  }

  static async start(world: World, data: string, ownLogin: boolean): Promise<Daemon> {
    const bin = join(root, "target", "debug", "ovra-daemon");
    const proc = spawn(bin, ["--ui-dir", join(root, "ui", "dist"), "--data-dir", data, "--fake-forge"], {
      stdio: ["ignore", "pipe", "ignore"],
      env: env(world, ownLogin),
      cwd: world.base,
    });
    const url = await new Promise<string>((ok, fail) => {
      let b = "";
      proc.stdout?.on("data", (c) => {
        b += c;
        const m = b.match(/^OVRA_URL=(\S+)$/m);
        if (m) ok(m[1]);
      });
      proc.on("exit", (code) => fail(new Error(`daemon exited ${code}`)));
    });
    const u = new URL(url);
    const ws = new WebSocket(`ws://${u.host}/ws?token=${u.searchParams.get("token") ?? ""}`);
    await new Promise((ok) => ws.addEventListener("open", ok));
    return new Daemon(proc, ws);
  }

  call<T = unknown>(method: string, params?: unknown): Promise<T> {
    const id = this.next++;
    this.ws.send(JSON.stringify({ id, method, params }));
    return new Promise((ok) => this.waiting.set(id, ok as (v: unknown) => void));
  }

  stop(): void {
    this.ws.close();
    this.proc.kill("SIGTERM");
  }
}

/** Says `text` and waits for what the Coordinator makes of it. */
async function say(d: Daemon, project: string, text: string, minutes: number): Promise<Entry[]> {
  const seen = (d.lines.get(project) ?? []).length;
  await d.call("coordinator.send", { project, text });
  const until = Date.now() + minutes * 60_000;
  while (Date.now() < until) {
    const fresh = (d.lines.get(project) ?? []).slice(seen);
    const mine = fresh.find((l) => l.kind === "you");
    const answer = mine ? fresh.filter((l) => l.reply_to === mine.id) : [];
    if (routeOf(answer)) return answer;
    await new Promise((ok) => setTimeout(ok, 500));
  }
  return [];
}

async function main(): Promise<void> {
  const a = args();
  if (a.selfCheck) {
    const wrong = selfCheck(readLines<GraderCheck>(join(root, "agents", "evals", "graders.jsonl")));
    for (const w of wrong) console.log(`FAIL ${w}`);
    if (wrong.length > 0) process.exit(1);
    console.log("graders give every recorded trace its verdict");
    return;
  }
  if (!existsSync(join(root, "target", "debug", "ovra-daemon"))) throw new Error("run `just build-headless` first");
  const cases = readLines<Case>(a.cases).filter((c) => !c.pending && (a.only.length === 0 || a.only.includes(c.id)));
  mkdirSync(a.out, { recursive: true });
  // Every play in a new world and daemon: a task an earlier play started
  // (stopped, not gone) changes what the Coordinator answers next.
  const fresh = async () => {
    const base = mkdtempSync(join(tmpdir(), "ovra-routes-"));
    const world = makeWorld(base);
    const d = await Daemon.start(world, join(base, "data"), a.ownLogin);
    const ids: Record<string, string> = {};
    for (const name of ["ios", "backend", "docs"] as const) {
      const p = await d.call<{ id: string }>("projects.add", { root: world[name] });
      ids[name] = p.id;
    }
    return { d, ids };
  };
  const results = [];
  for (const c of cases) {
    const plays = [];
    for (let run = 0; run < a.runs; run++) {
      const { d, ids } = await fresh();
      const project = ids[c.project];
      for (const line of c.before ?? []) await say(d, project, line, a.minutes);
      const lines = await say(d, project, c.say, a.minutes);
      d.stop();
      const trace = traceOf(lines);
      const why = grade(c, trace);
      plays.push({ pass: why.length === 0, why, route: trace.route, reply: trace.reply.slice(0, 300) });
      console.log(
        `${why.length === 0 ? "PASS" : "FAIL"} ${c.id}${a.runs > 1 ? ` #${run + 1}` : ""}${why.length ? `: ${why.join("; ")}` : ""}`,
      );
    }
    const passed = plays.filter((p) => p.pass).length;
    if (a.runs > 1) console.log(`     ${c.id}: ${rate(passed, a.runs)}`);
    results.push({ id: c.id, expect: c.expect, passed, runs: a.runs, plays });
  }
  const passed = results.reduce((n, r) => n + r.passed, 0);
  const plays = results.length * a.runs;
  writeFileSync(join(a.out, "routes.json"), JSON.stringify({ passed, plays, results }, null, 1));
  console.log(`${rate(passed, plays)} as expected -> ${a.out}`);
}

await main();
