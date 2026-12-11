// Typical asks against the Coordinator's role prompt: does each become an
// answer, a task or a question back, as it should (agents/evals/routes.jsonl,
// docs/specs/task-numbers.md)? Run it after each change to a role prompt.
//
//   node tests/agents/flows/routes.ts [--only id,id] [--cases file] [--own-login] [--out dir]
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

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../../..");

type Route = "answer" | "task" | "ask_back" | "to_task";

interface Case {
  id: string;
  project: "ios" | "backend" | "docs";
  /** Lines said first, in the same conversation; what they become does not count. */
  before?: string[];
  say: string;
  expect: Route;
  from?: string;
  /** Words the reply must not hold, any letter case (internal terms the person never needs, owner 2026-12-11). */
  without?: string[];
  /** Why the runner cannot play it yet; it is skipped. */
  pending?: string;
}

interface Entry {
  id: number;
  kind: string;
  reply_to?: number;
  text?: string;
  task?: string;
}

/** What the Coordinator's lines for the person's line became. */
function routeOf(lines: Entry[]): Route | null {
  if (lines.some((l) => l.kind === "started" || l.kind === "not_started" || l.kind === "proposed")) return "task";
  if (lines.some((l) => l.kind === "forwarded")) return "to_task";
  const reply = lines.find((l) => l.kind === "reply");
  if (!reply) return null;
  return (reply.text ?? "").trim().endsWith("?") ? "ask_back" : "answer";
}

function readCases(file: string): Case[] {
  return readFileSync(file, "utf8")
    .split("\n")
    .filter((l) => l.trim())
    .map((l) => JSON.parse(l) as Case);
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
  private constructor(
    readonly proc: ChildProcess,
    private ws: WebSocket,
  ) {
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
  if (!existsSync(join(root, "target", "debug", "ovra-daemon"))) throw new Error("run `just build-headless` first");
  const cases = readCases(a.cases).filter((c) => !c.pending && (a.only.length === 0 || a.only.includes(c.id)));
  mkdirSync(a.out, { recursive: true });
  const base = mkdtempSync(join(tmpdir(), "ovra-routes-"));
  const world = makeWorld(base);
  const d = await Daemon.start(world, join(base, "data"), a.ownLogin);
  const ids: Record<string, string> = {};
  for (const name of ["ios", "backend", "docs"] as const) {
    const p = await d.call<{ id: string }>("projects.add", { root: world[name] });
    ids[name] = p.id;
  }
  const results = [];
  for (const c of cases) {
    const project = ids[c.project];
    await d.call("coordinator.start_over", { project });
    for (const line of c.before ?? []) await say(d, project, line, a.minutes);
    const lines = await say(d, project, c.say, a.minutes);
    const got = routeOf(lines) ?? "none";
    for (const l of lines) if (l.task) await d.call("orchestration.stop", { task: l.task });
    const reply = lines.find((l) => l.kind === "reply")?.text ?? "";
    const said = (c.without ?? []).filter((w) => new RegExp(`\\b${w}\\b`, "i").test(reply));
    const pass = got === c.expect && said.length === 0;
    results.push({ id: c.id, expect: c.expect, got, said, pass, reply: reply.slice(0, 300) });
    const words = said.length > 0 ? `, said ${said.join(", ")}` : "";
    console.log(`${pass ? "PASS" : "FAIL"} ${c.id}: expected ${c.expect}, got ${got}${words}`);
  }
  d.stop();
  const passed = results.filter((r) => r.pass).length;
  writeFileSync(join(a.out, "routes.json"), JSON.stringify({ passed, total: results.length, results }, null, 1));
  console.log(`${passed}/${results.length} as expected -> ${a.out}`);
}

await main();
