// Real-flow runs: the headless daemon with the real `claude`, sample projects
// (tests/agents/flows/fixtures.ts) and a person who answers what Ovra puts in
// front of them (person.ts). Each scenario writes what happened to
// target/flows/<run>/<scenario>/: every press, every screen that changed,
// the daemon's events, stalls, what the checks found on disk and the cost.
//
//   node tests/agents/flows/run.ts [--only id,id] [--level auto] [--jobs 3] [--out dir]
//
// The key: OVRA_TEST_API_KEY (or ANTHROPIC_API_KEY) goes into the daemon's
// environment only, as ANTHROPIC_API_KEY; it is never printed or written.
import { type ChildProcess, spawn } from "node:child_process";
import { appendFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium, type Page } from "@playwright/test";
import { makeWorld, type World } from "./fixtures.ts";
import { type Answers, actOnce, type Press, shownText } from "./person.ts";
import { type Scenario, type Step, scenarios } from "./scenarios.ts";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../../..");

interface Args {
  only: string[];
  level?: string;
  jobs: number;
  out: string;
  model: string;
}

function args(): Args {
  const a = process.argv.slice(2);
  const get = (name: string) => {
    const i = a.indexOf(`--${name}`);
    return i >= 0 ? a[i + 1] : undefined;
  };
  const stamp = new Date().toISOString().replace(/[:.]/g, "-").slice(0, 19);
  return {
    only: (get("only") ?? "").split(",").filter(Boolean),
    level: get("level"),
    jobs: Number(get("jobs") ?? 3),
    out: resolve(get("out") ?? join(root, "target", "flows", stamp)),
    model: get("model") ?? "sonnet",
  };
}

/** The daemon's environment: a plain user's, with the test key. */
function daemonEnv(world: World, model: string): NodeJS.ProcessEnv {
  const key = process.env.OVRA_TEST_API_KEY ?? process.env.ANTHROPIC_API_KEY;
  if (!key) throw new Error("set OVRA_TEST_API_KEY (an Anthropic API key for test runs)");
  const env: NodeJS.ProcessEnv = {
    PATH: process.env.PATH,
    HOME: world.home,
    LANG: "C.UTF-8",
    TERM: "xterm-256color",
    ANTHROPIC_API_KEY: key,
    ANTHROPIC_MODEL: model,
    ANTHROPIC_SMALL_FAST_MODEL: "haiku",
  };
  for (const name of ["HTTPS_PROXY", "HTTP_PROXY", "NO_PROXY", "SSL_CERT_FILE", "NODE_EXTRA_CA_CERTS", "RUST_LOG"]) {
    if (process.env[name]) env[name] = process.env[name];
  }
  return env;
}

class Daemon {
  private next = 1;
  /** The Coordinator's last entry per project, and when it last streamed. */
  last = new Map<string, { kind: string; text: string; id: number }>();
  streamedAt = 0;
  private waiting = new Map<number, (v: unknown) => void>();
  readonly proc: ChildProcess;
  readonly url: string;
  private ws: WebSocket;
  readonly log: string;
  private constructor(proc: ChildProcess, url: string, ws: WebSocket, log: string) {
    this.proc = proc;
    this.url = url;
    this.ws = ws;
    this.log = log;
    ws.addEventListener("message", (e) => {
      const frame = JSON.parse(String(e.data));
      if (typeof frame.id === "number" && this.waiting.has(frame.id)) {
        const r = frame.result ?? { error: frame.error };
        this.waiting.get(frame.id)?.(r && typeof r === "object" && "data" in r ? r.data : r);
        this.waiting.delete(frame.id);
      } else {
        const ev = frame.event;
        if (ev?.type === "coordinator.partial") {
          this.streamedAt = Date.now();
          return;
        }
        if (ev?.type === "coordinator.message" && ev.data?.entry) {
          this.last.set(ev.data.project, ev.data.entry);
          if (ev.data.answering?.length) this.streamedAt = Date.now();
        }
        if (ev?.type === "agents.text_delta") return;
        appendFileSync(log, `${JSON.stringify({ t: Date.now(), ...frame })}\n`);
      }
    });
  }

  static async start(world: World, out: string, model: string): Promise<Daemon> {
    const data = join(world.base, "data");
    mkdirSync(data, { recursive: true });
    const bin = join(root, "target", "debug", "ovra-daemon");
    const proc = spawn(bin, ["--ui-dir", join(root, "ui", "dist"), "--data-dir", data, "--fake-forge"], {
      stdio: ["ignore", "pipe", "pipe"],
      env: daemonEnv(world, model),
      cwd: world.base,
    });
    proc.stderr?.on("data", (c) => appendFileSync(join(out, "daemon.log"), c));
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
    return new Daemon(proc, url, ws, join(out, "events.jsonl"));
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

interface Session {
  id: string;
  project: string;
  title: string;
  status: { state: string; message?: string };
  usage?: { cost_micro_usd?: number };
  access?: string;
  mode?: unknown;
}

const BUSY = new Set(["queued", "preparing", "starting", "working", "waiting_for_approval"]);

function statusWord(s: Session): string {
  return s.status?.state ?? "unknown";
}

async function projectIds(d: Daemon): Promise<string[]> {
  const r = await d.call<{ id: string }[]>("projects.list");
  return Array.isArray(r) ? r.map((p) => p.id) : [];
}

async function sessions(d: Daemon): Promise<Session[]> {
  const all: Session[] = [];
  for (const project of await projectIds(d)) {
    const r = await d.call<Session[]>("agents.list", { project });
    if (Array.isArray(r)) all.push(...r);
  }
  return all;
}

interface Note {
  at: number;
  kind: "stall" | "hidden-ask" | "step-fail" | "timeout" | "error";
  text: string;
}

interface Result {
  id: string;
  title: string;
  level: string;
  seconds: number;
  presses: Press[];
  notes: Note[];
  checks: string[];
  cost: number;
  sessions: { title: string; status: string; access?: string }[];
}

class Recorder {
  n = 0;
  last = "";
  private page: Page;
  private out: string;
  constructor(page: Page, out: string) {
    this.page = page;
    this.out = out;
  }

  /** A screenshot and the page's text, when the text changed since the last one. */
  async snap(label: string, force = false): Promise<void> {
    const text = await this.page
      .locator("body")
      .evaluate(shownText)
      .catch(() => "");
    const sig = text.replace(/\d+\s?(s|sec|min|m)\b/g, "");
    if (!force && sig === this.last) return;
    this.last = sig;
    this.n++;
    const name = `${String(this.n).padStart(3, "0")}-${label}`;
    writeFileSync(join(this.out, `${name}.txt`), text);
    await this.page.screenshot({ path: join(this.out, `${name}.png`) }).catch(() => {});
  }
}

async function openCoordinator(page: Page, project: string): Promise<void> {
  // One project: its Coordinator row. Several: the head of the project's block opens its Coordinator.
  const nav = page.getByRole("navigation", { name: "Tasks" });
  const block = nav.getByRole("region", { name: project, exact: true });
  if (project && (await block.count())) {
    await block
      .getByRole("button", { name: new RegExp(`^${escapeRe(project)}\\b`) })
      .first()
      .click();
  } else {
    const row = nav.getByRole("button", { name: /^Coordinator/ }).first();
    if (await row.isVisible().catch(() => false)) await row.click();
  }
  await page.waitForTimeout(500);
}

/** Drops a file on the Coordinator's box as the Finder would. */
async function attach(page: Page, file: string): Promise<void> {
  const text = readFileSync(file, "utf8");
  const name = file.split("/").pop() ?? "file";
  await page.getByRole("textbox", { name: "Tell the Coordinator what to do" }).evaluate(
    (box, [content, fileName]) => {
      const dt = new DataTransfer();
      dt.items.add(new File([content], fileName, { type: "text/html" }));
      for (const type of ["dragenter", "dragover", "drop"]) {
        box.dispatchEvent(new DragEvent(type, { dataTransfer: dt, bubbles: true, cancelable: true }));
      }
    },
    [text, name],
  );
  await page.waitForTimeout(1500);
}

async function say(page: Page, step: Extract<Step, { say: string }>, world: World, folder: string): Promise<void> {
  await openCoordinator(page, step.in ?? folder);
  const box = page.getByRole("textbox", { name: "Tell the Coordinator what to do" });
  await box.click();
  if (step.attach === "spec") await attach(page, world.spec);
  await page.keyboard.insertText(step.say.replace("{spec}", world.spec));
  await page.keyboard.press("ControlOrMeta+Enter");
}

/**
 * Lets the work run, acting as the person, until nothing works and nothing
 * waits for 25 s, or `minutes` pass.
 */
async function settle(
  page: Page,
  d: Daemon,
  rec: Recorder,
  res: Result,
  t0: number,
  minutes: number,
  step: Step,
): Promise<void> {
  const answers = "say" in step ? (step.answers ?? {}) : {};
  const end = Date.now() + minutes * 60_000;
  let quietSince = 0;
  let lastChange = Date.now();
  let lastSig = "";
  let waitingSince = 0;
  let replies = 0;
  while (Date.now() < end) {
    await page.waitForTimeout(3000);
    let press: Press | null = null;
    try {
      press = await actOnce(page, answers, t0);
    } catch (e) {
      res.notes.push({ at: Math.round((Date.now() - t0) / 1000), kind: "error", text: String(e).slice(0, 300) });
    }
    if (press) {
      await rec.snap(`after-${press.kind}`, true);
      res.presses.push(press);
      quietSince = 0;
      continue;
    }
    const all = await sessions(d);
    const busy = all.filter((s) => BUSY.has(statusWord(s)));
    const waiting = all.filter((s) => statusWord(s) === "waiting_for_approval");
    const sig = JSON.stringify(all.map((s) => [s.id, statusWord(s), s.usage?.cost_micro_usd]));
    if (sig !== lastSig) {
      lastSig = sig;
      lastChange = Date.now();
    }
    await rec.snap("change");
    const at = Math.round((Date.now() - t0) / 1000);
    if (waiting.length > 0) {
      waitingSince ||= Date.now();
      // An approval waits but none is on screen: the person has to go and find it.
      if (Date.now() - waitingSince > 20_000) {
        res.notes.push({
          at,
          kind: "hidden-ask",
          text: `waits for approval but nothing on screen: ${waiting.map((s) => s.title).join(", ")}`,
        });
        await rec.snap("hidden-ask", true);
        const row = page
          .getByRole("navigation", { name: "Tasks" })
          .getByRole("button", { name: new RegExp(`^${escapeRe(waiting[0].title)}`) })
          .first();
        if (await row.isVisible().catch(() => false)) {
          await row.click();
          res.presses.push({
            at,
            kind: "navigate",
            label: `open task ${waiting[0].title}`,
            context: "went looking for the approval",
            where: "",
          });
        }
        waitingSince = Date.now();
      }
    } else waitingSince = 0;
    if (busy.length > 0 && Date.now() - lastChange > 180_000) {
      res.notes.push({
        at,
        kind: "stall",
        text: `no change for 3 min: ${busy.map((s) => `${s.title} (${statusWord(s)})`).join(", ")}`,
      });
      await rec.snap("stall", true);
      lastChange = Date.now();
    }
    const streaming = Date.now() - d.streamedAt < 15_000;
    if (busy.length === 0 && !streaming) {
      quietSince ||= Date.now();
      // The Coordinator asked back in words: the person answers in the box, at most twice a step.
      const asked = [...d.last.values()].find((e) => e.kind === "reply" && /\?|Tell me|Which /.test(e.text));
      if (asked && !answers.hold && replies < 2 && Date.now() - quietSince > 5_000) {
        const reply = replyFor(asked.text, answers);
        const box = page.getByRole("textbox", { name: "Tell the Coordinator what to do" });
        await box.click();
        await page.keyboard.insertText(reply);
        await page.keyboard.press("ControlOrMeta+Enter");
        d.last.clear();
        replies++;
        res.presses.push({ at, kind: "typed", label: reply, context: squash(asked.text), where: "Coordinator" });
        await rec.snap("replied", true);
        quietSince = 0;
        continue;
      }
      if (Date.now() - quietSince > 25_000) return;
    } else quietSince = 0;
  }
  res.notes.push({
    at: Math.round((Date.now() - t0) / 1000),
    kind: "timeout",
    text: `still going after ${minutes} min`,
  });
  await rec.snap("timeout", true);
}

function squash(text: string): string {
  return text.replace(/\s+/g, " ").trim().slice(0, 400);
}

function replyFor(text: string, answers: Answers): string {
  for (const [pattern, reply] of answers.words ?? []) if (pattern.test(text)) return reply;
  return "Yes, go ahead with what you suggest.";
}

function escapeRe(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&").slice(0, 40);
}

async function setLevel(d: Daemon, level: string, root?: string): Promise<void> {
  const projects = await d.call<{ id: string; root: string }[]>("projects.list");
  for (const project of projects.filter((p) => !root || p.root === root).map((p) => p.id)) {
    const policy = await d.call<Record<string, unknown>>("policy.get", { project });
    const kept = await d.call("policy.set", { project, policy: { ...policy, new_tasks: level } });
    if (kept && typeof kept === "object" && "error" in kept) throw new Error(`policy.set: ${JSON.stringify(kept)}`);
  }
}

async function runOne(s: Scenario, a: Args): Promise<Result> {
  const out = join(a.out, s.id);
  mkdirSync(out, { recursive: true });
  const world = makeWorld(mkdtempSync(join(tmpdir(), `flow-${s.id}-`)));
  const level = s.level ?? a.level ?? "default";
  const res: Result = {
    id: s.id,
    title: s.title,
    level,
    seconds: 0,
    presses: [],
    notes: [],
    checks: [],
    cost: 0,
    sessions: [],
  };
  const d = await Daemon.start(world, out, a.model);
  const browser = await chromium.launch();
  const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  const rec = new Recorder(page, out);
  const t0 = Date.now();
  try {
    await page.goto(d.url);
    const first = s.projects[0];
    await page.getByRole("button", { name: "Type a path instead" }).click();
    await page.keyboard.insertText(world[first]);
    await page.keyboard.press("Enter");
    await page.getByRole("button", { name: "Open the project without a task" }).click();
    // The other projects open as the person opens them: Open a folder…, then the path.
    for (const other of s.projects.slice(1)) {
      await page
        .getByRole("button", { name: /^Open a folder/ })
        .first()
        .click();
      const dialog = page.getByRole("dialog");
      const field = dialog.getByRole("textbox").first();
      await field.fill(world[other]);
      await field.press("Enter");
      await page.waitForTimeout(500);
      await dialog.getByRole("button", { name: "Open", exact: true }).click();
      await page.waitForTimeout(1500);
    }
    if (process.env.FLOWS_PROBE) {
      writeFileSync(join(out, "nav.aria.txt"), await page.getByRole("navigation", { name: "Tasks" }).ariaSnapshot());
      writeFileSync(join(out, "body.aria.txt"), await page.locator("body").ariaSnapshot());
    }
    if (level !== "default") await setLevel(d, level);
    for (const [name, lv] of Object.entries(s.levels ?? {}))
      await setLevel(d, lv as string, world[name as keyof World]);
    await page.waitForTimeout(1500);
    await rec.snap("start", true);
    for (const step of s.steps) {
      if ("say" in step) {
        await say(page, step, world, basename(world[s.projects[0]]));
        await rec.snap("said", true);
        await settle(page, d, rec, res, t0, step.minutes ?? s.minutes ?? 15, step);
      } else if ("stopAfter" in step) {
        await page.waitForTimeout(step.stopAfter * 1000);
        await rec.snap("before-stop", true);
        for (const ses of await sessions(d))
          if (BUSY.has(statusWord(ses))) await d.call("agents.stop", { session: ses.id });
        await page.waitForTimeout(3000);
        await rec.snap("stopped", true);
      } else if ("page" in step) {
        await step.page(page, world, (label) => rec.snap(label, true));
      }
    }
  } catch (e) {
    res.notes.push({
      at: Math.round((Date.now() - t0) / 1000),
      kind: "step-fail",
      text: String(e).split("\n").slice(0, 3).join(" | "),
    });
    await rec.snap("fail", true);
  }
  res.seconds = Math.round((Date.now() - t0) / 1000);
  const all = await sessions(d).catch(() => [] as Session[]);
  // What the person reads at the end: each task's own page, and what each agent said.
  const nav = page.getByRole("navigation", { name: "Tasks" });
  for (const ses of all) {
    writeFileSync(
      join(out, `transcript-${ses.id}.json`),
      JSON.stringify(await d.call("agents.transcript", { session: ses.id }), null, 1),
    );
    const row = nav.getByRole("button", { name: new RegExp(`^${escapeRe(ses.title)}`) }).first();
    if (await row.isVisible().catch(() => false)) {
      await row.click().catch(() => {});
      await page.waitForTimeout(800);
      await rec.snap(`final-${ses.id}`, true);
    }
  }
  await openCoordinator(page, basename(world[s.projects[0]])).catch(() => {});
  await page.waitForTimeout(800);
  await rec.snap("final-coordinator", true);
  res.cost = all.reduce((sum, x) => sum + (x.usage?.cost_micro_usd ?? 0), 0) / 1e6;
  res.sessions = all.map((x) => ({ title: x.title, status: statusWord(x), access: x.access }));
  try {
    res.checks = s.check ? s.check(world) : [];
  } catch (e) {
    res.checks = [`check threw: ${String(e).slice(0, 200)}`];
  }
  for (const e of errors) res.notes.push({ at: 0, kind: "error", text: `page error: ${e.slice(0, 200)}` });
  writeFileSync(join(out, "result.json"), JSON.stringify(res, null, 1));
  writeFileSync(join(out, "world.json"), JSON.stringify(world, null, 1));
  await browser.close();
  d.stop();
  return res;
}

async function main(): Promise<void> {
  const a = args();
  if (!existsSync(join(root, "target", "debug", "ovra-daemon"))) throw new Error("run `just build-headless` first");
  const chosen = scenarios.filter((s) => a.only.length === 0 || a.only.includes(s.id));
  mkdirSync(a.out, { recursive: true });
  console.log(`${chosen.length} scenarios -> ${a.out}`);
  const results: Result[] = [];
  const queue = [...chosen];
  await Promise.all(
    Array.from({ length: Math.min(a.jobs, queue.length) }, async () => {
      for (let s = queue.shift(); s; s = queue.shift()) {
        const r = await runOne(s, a).catch((e) => {
          console.log(`${s.id} crashed: ${e}`);
          return null;
        });
        if (!r) continue;
        results.push(r);
        console.log(
          `${r.id} ${r.level}: ${r.seconds}s, $${r.cost.toFixed(2)}, presses ${r.presses.length}, notes ${r.notes.length}, checks failed ${r.checks.length}`,
        );
      }
    }),
  );
  writeFileSync(join(a.out, "summary.json"), JSON.stringify(results, null, 1));
}

await main();
