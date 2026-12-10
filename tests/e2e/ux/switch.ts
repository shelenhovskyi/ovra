// How fast the window switches between conversations: from a press on a row
// of the task list to the conversation shown and scrolled to its end.
//
//   just ux tests/e2e/ux/switch.ts [--browser webkit] [--runs 3] [--profile]
//
// Seeds three tasks of 360 entries of rich Markdown ("Scroll" in the fake
// agent), a long one ("Long"), a task in eight agents ("Split") and a
// Coordinator conversation of twenty long answers, then presses rows the way
// a person does: each conversation once (first show), then round and round
// (shown again). For each it reports the milliseconds until the heading, the
// conversation's last entry at the bottom of its box in a frame and that
// frame drawn ("shown"), and until nothing in the centre changed for 300 ms
// ("settled", less those 300 ms). Each run is a fresh page.
// --profile saves Chromium's CPU profile of the repeated switches to
// <out>/switch.cpuprofile (open it in DevTools) and prints the functions
// that took the most time themselves.
// Not part of `just e2e`: times depend on the machine, so compare runs on one
// machine, before and after a change. The budget for switching lives in
// tests/e2e/specs/switch-speed.spec.ts.

import { writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { call, type Page, title, until } from "./harsh-kit.ts";
import type { Session } from "./run.ts";
import { COORDINATOR } from "./smooth.ts";

type Info = { id: string; status: { state: string } };
type Started = { workers: { session: string }[] };
type Timing = { row: string; shown: number; settled: number; items: number };

async function idle(url: string, project: string, sessions: string[]): Promise<void> {
  await until(
    "sessions idle",
    async () => {
      for (const p of (await call(url, "permissions.pending")) as { id: string; session: string }[])
        await call(url, "permissions.answer", { id: p.id, decision: "allow" });
      const list = (await call(url, "agents.list", { project })) as Info[];
      return sessions.every((id) => list.find((s) => s.id === id)?.status.state !== "working") ? true : undefined;
    },
    90000,
  );
}

async function seed(url: string, project: string): Promise<void> {
  await call(url, "agents.set_limit", { limit: 8 });
  const ids: string[] = [];
  for (const prompt of [title("Scroll", 1), title("Scroll", 2), title("Scroll", 3), title("Long", 1)]) {
    const task = (await call(url, "orchestration.start", { project, prompt, solo: true })) as Started;
    ids.push(task.workers[0]?.session ?? "");
  }
  await call(url, "orchestration.start", {
    project,
    prompt: title("Split", 1),
    limits: { max_workers: 8, budget_micro_usd: null },
  });
  await idle(url, project, ids);
  // Twenty long answers in the Coordinator's conversation.
  for (let i = 0; i < 4; i++)
    for (const text of COORDINATOR) {
      const before = await said(url, project);
      await call(url, "coordinator.send", { project, text: `${text}\n\nRight?` });
      await until("the Coordinator's answer", async () =>
        (await said(url, project)) >= before + 2 ? true : undefined,
      );
    }
  const all = (await call(url, "agents.list", { project })) as Info[];
  await idle(
    url,
    project,
    all.map((s) => s.id),
  );
}

async function said(url: string, project: string): Promise<number> {
  const thread = (await call(url, "coordinator.history", { project })) as { entries?: unknown[] };
  return thread.entries?.length ?? 0;
}

/**
 * Presses the list row whose text starts with `start` and times, in the page,
 * until a frame shows `start` in the centre's heading and its conversation
 * (taller than its box when `long`) at its end, and that frame is drawn; then
 * until the centre is still for 300 ms.
 */
async function press(page: Page, start: string, long: boolean): Promise<Timing> {
  const t = await page.evaluate(
    async ({ start, long }) => {
      const rows = [...document.querySelectorAll<HTMLElement>("nav[aria-label=Tasks] [data-row]")];
      const row = rows.find((r) => (r.textContent ?? "").trim().startsWith(start));
      if (!row) throw new Error(`no row ${start}`);
      const centre = document.querySelector<HTMLElement>("[data-testid=centre-place]");
      if (!centre) throw new Error("no centre");
      let changed = performance.now();
      const seen = new MutationObserver(() => {
        changed = performance.now();
      });
      seen.observe(centre, { subtree: true, childList: true, characterData: true, attributes: true });
      const ready = (): boolean => {
        const heads = [...centre.querySelectorAll("h1, h2, [role=heading]")];
        if (!heads.some((h) => (h.textContent ?? "").includes(start))) return false;
        // The conversation: the box that scrolls around the centre's last list item, at its end.
        const items = centre.getElementsByTagName("li");
        let box: HTMLElement | null = items[items.length - 1]?.parentElement ?? null;
        while (box && box !== centre && !/auto|scroll/.test(getComputedStyle(box).overflowY)) box = box.parentElement;
        if (!box || (long && box.scrollHeight < box.clientHeight + 100)) return false;
        return (
          (box.style.flexDirection === "column-reverse"
            ? -box.scrollTop
            : box.scrollHeight - box.scrollTop - box.clientHeight) <= 2
        );
      };
      let items = 0;
      const t0 = performance.now();
      row.click();
      const shown = await new Promise<number>((done) => {
        const check = (): void => {
          if (ready()) {
            items = centre.getElementsByTagName("li").length;
            // A task posted from the frame's callbacks runs once that frame is drawn.
            const after = new MessageChannel();
            after.port1.onmessage = () => done(performance.now() - t0);
            after.port2.postMessage(0);
          } else if (performance.now() - t0 > 10000) done(Number.NaN);
          else requestAnimationFrame(check);
        };
        requestAnimationFrame(check);
      });
      await new Promise<void>((done) => {
        const wait = (): void => {
          if (performance.now() - changed >= 300 || performance.now() - t0 > 5000) done();
          else setTimeout(wait, 20);
        };
        wait();
      });
      seen.disconnect();
      if (Number.isNaN(shown)) {
        const entries = centre.querySelectorAll("li");
        const heads = [...centre.querySelectorAll("h1, h2, [role=heading]")].map((h) => h.textContent);
        throw new Error(`not ready: ${entries.length} entries, heads ${JSON.stringify(heads).slice(0, 300)}`);
      }
      return { shown, settled: Math.max(shown, changed - t0), items };
    },
    { start, long },
  );
  return { row: start, shown: Math.round(t.shown), settled: Math.round(t.settled), items: t.items };
}

const median = (xs: number[]): number => [...xs].sort((a, b) => a - b)[Math.floor(xs.length / 2)] ?? Number.NaN;

export default async function switching(session: Session): Promise<void> {
  const root = Object.values(session.roots)[0];
  if (!root) throw new Error("no fixture");
  const runs = Number(process.argv[process.argv.indexOf("--runs") + 1]) || 1;
  const profile = process.argv.includes("--profile");
  const { url } = session;
  const project = ((await call(url, "projects.add", { root })) as { id: string }).id;
  await seed(url, project);
  const out = dirname(await session.shot("switch-seeded"));
  const engine = session.browser.browserType().name();
  const rows = ["Scroll 1:", "Scroll 2:", "Scroll 3:", "Long 1:", "Split 1:", "Coordinator"];
  const first: Timing[][] = [];
  const again: Timing[][] = [];
  for (let run = 0; run < runs; run++) {
    const context = await session.browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme: "dark" });
    await context.addInitScript((id) => localStorage.setItem("ovra.project", id), project);
    const page = await context.newPage();
    // What the window asks the core for, by method, while it switches round and round.
    const calls = new Map<string, number>();
    let counting = false;
    page.on("websocket", (ws) =>
      ws.on("framesent", (frame) => {
        const method = counting ? String(JSON.parse(String(frame.payload)).method ?? "") : "";
        if (method) calls.set(method, (calls.get(method) ?? 0) + 1);
      }),
    );
    await page.goto(url);
    const list = page.getByRole("navigation", { name: "Tasks" });
    // Finished tasks fold under "N done".
    const done = list.getByRole("button", { name: /\d+ done/ });
    await done.first().waitFor({ timeout: 20000 });
    if (await done.isVisible()) await done.click();
    await list
      .locator("[data-row]")
      .filter({ hasText: "Scroll 1:" })
      .first()
      .waitFor({ timeout: 20000 })
      .catch(async (err) => {
        await page.screenshot({ path: join(out, "switch-failure.png") });
        throw err;
      });
    await page.waitForTimeout(1000);
    const one: Timing[] = [];
    for (const r of rows) one.push(await press(page, r, r !== "Split 1:"));
    first.push(one);
    const cdp = profile && engine === "chromium" ? await context.newCDPSession(page) : null;
    if (cdp) {
      await cdp.send("Profiler.enable");
      await cdp.send("Profiler.setSamplingInterval", { interval: 200 });
      await cdp.send("Profiler.start");
    }
    const rounds: Timing[] = [];
    const metrics = engine === "chromium" ? await context.newCDPSession(page) : null;
    await metrics?.send("Performance.enable");
    const sample = async (): Promise<Record<string, number>> =>
      Object.fromEntries(
        ((await metrics?.send("Performance.getMetrics"))?.metrics ?? []).map((m) => [m.name, m.value * 1000]),
      );
    counting = true;
    for (let round = 0; round < 3; round++)
      for (const r of rows) {
        const before = await sample();
        const t = await press(page, r, r !== "Split 1:");
        const after = await sample();
        const d = (k: string): number => Math.round((after[k] ?? 0) - (before[k] ?? 0));
        if (metrics)
          session.note(
            `${r} shown ${t.shown} ms, ${t.items} items: script ${d("ScriptDuration")}, style ${d("RecalcStyleDuration")}, layout ${d("LayoutDuration")}, task ${d("TaskDuration")}`,
          );
        rounds.push(t);
      }
    again.push(rounds);
    counting = false;
    const asked = [...calls.entries()].sort((a, b) => b[1] - a[1]).map(([m, n]) => `${m} ${n}`);
    session.note(`calls to the core over ${rounds.length} switches: ${asked.join(", ") || "none"}`);
    if (cdp) {
      const { profile: p } = (await cdp.send("Profiler.stop")) as {
        profile: {
          nodes: { id: number; callFrame: { functionName: string; url: string; lineNumber: number } }[];
          samples: number[];
          timeDeltas: number[];
        };
      };
      writeFileSync(join(out, "switch.cpuprofile"), JSON.stringify(p));
      const self = new Map<number, number>();
      for (const [i, id] of p.samples.entries()) self.set(id, (self.get(id) ?? 0) + (p.timeDeltas[i] ?? 0));
      const by = new Map<string, number>();
      for (const n of p.nodes) {
        const f = n.callFrame;
        const key = `${f.functionName || "(anon)"} ${f.url.split("/").pop()}:${f.lineNumber}`;
        by.set(key, (by.get(key) ?? 0) + (self.get(n.id) ?? 0) / 1000);
      }
      const top = [...by.entries()]
        .filter(([k]) => !k.startsWith("(idle)") && !k.startsWith("(program)"))
        .sort((a, b) => b[1] - a[1])
        .slice(0, 30);
      session.note(`self time, ms\n${top.map(([k, ms]) => `${ms.toFixed(1)} ${k}`).join("\n")}`);
      console.log(top.map(([k, ms]) => `${ms.toFixed(1)} ${k}`).join("\n"));
    }
    await context.close();
  }
  const lines = rows.map((r) => {
    const f = first.map((x) => x.find((t) => t.row === r) as Timing);
    const a = again.flatMap((x) => x.filter((t) => t.row === r));
    return `| ${r} | ${median(f.map((t) => t.shown))} | ${median(f.map((t) => t.settled))} | ${median(a.map((t) => t.shown))} | ${median(a.map((t) => t.settled))} |`;
  });
  const md = `# Switching, ${engine}, ${runs} run(s), median ms\n\n| row | first shown | first settled | again shown | again settled |\n| --- | ---: | ---: | ---: | ---: |\n${lines.join("\n")}\n`;
  writeFileSync(join(out, "switch.md"), md);
  writeFileSync(join(out, "switch.json"), `${JSON.stringify({ engine, first, again }, null, 2)}\n`);
  console.log(md);
}
