// Soak: many fake agent sessions in rounds, then the window at rest. Counts
// what a person feels after a long day of tasks: memory each session leaves
// in the core, memory that grows round over round (a leak), and work the
// window and the core still do once every agent is done (frames it asks
// for, changes to the page, CPU). Run with `just soak`; outside the gate.
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, type Page, test } from "@playwright/test";
import { Client, fakeAgentBin, settledRssMb, startDaemon } from "../daemon";
import { report } from "../metrics";

const SESSIONS = 8;
const ROUNDS = 3;
const REST_MS = 3_000;

type Session = { id: string; status: { state: string } };

/** CPU seconds the process used so far (Linux), or null elsewhere. */
function cpuSeconds(pid: number): number | null {
  try {
    const fields = readFileSync(`/proc/${pid}/stat`, "utf8").split(") ")[1]?.split(" ") ?? [];
    return (Number(fields[11]) + Number(fields[12])) / 100;
  } catch {
    return null;
  }
}

async function untilAllRest(client: Client, project: string, count: number): Promise<void> {
  await expect
    .poll(
      async () => {
        const sessions = await client.call<Session[]>("agents.list", { project });
        return sessions.length >= count && sessions.every((s) => !["starting", "working"].includes(s.status.state));
      },
      { timeout: 60_000, intervals: [200] },
    )
    .toBe(true);
}

/** Frames the window asked for and changes to its page over `ms`, per second. */
async function atRest(page: Page, ms: number): Promise<{ frames: number; mutations: number }> {
  return page.evaluate(async (ms) => {
    const counter = window as unknown as { soakFrames: number };
    const startFrames = counter.soakFrames;
    let mutations = 0;
    const observer = new MutationObserver((records) => {
      mutations += records.length;
    });
    observer.observe(document.body, { subtree: true, childList: true, attributes: true, characterData: true });
    await new Promise((done) => setTimeout(done, ms));
    observer.disconnect();
    return { frames: ((counter.soakFrames - startFrames) * 1000) / ms, mutations: (mutations * 1000) / ms };
  }, ms);
}

test("soak: rounds of fake agent sessions, then the window and the core at rest", async ({ page }) => {
  test.setTimeout(300_000);
  const daemon = await startDaemon(undefined, { bin: fakeAgentBin(), args: ["--fake-agent"] });
  const client = await Client.connect(daemon.url);
  try {
    const dir = mkdtempSync(join(tmpdir(), "ovra-soak-"));
    writeFileSync(join(dir, "README.md"), "soak\n");
    // A git project, so each session works in its own copy as a person's tasks do.
    const git = (...args: string[]) => execFileSync("git", ["-C", dir, ...args], { stdio: "ignore" });
    git("init", "-q");
    git("add", ".");
    git("-c", "user.name=soak", "-c", "user.email=soak@example.invalid", "commit", "-qm", "init");
    const project = (await client.call<{ id: string }>("projects.add", { root: dir })).id;
    // Counts every frame the window asks for (requestAnimationFrame), from the first script on.
    await page.addInitScript((id) => {
      localStorage.setItem("ovra.project", id);
      const counter = window as unknown as { soakFrames: number };
      counter.soakFrames = 0;
      const ask = window.requestAnimationFrame.bind(window);
      window.requestAnimationFrame = (callback) => {
        counter.soakFrames++;
        return ask(callback);
      };
    }, project);
    await page.goto(daemon.url);
    await page.getByRole("navigation", { name: "Tasks" }).waitFor();
    const before = await settledRssMb(daemon.pid);

    const afterRound: number[] = [];
    for (let round = 1; round <= ROUNDS; round++) {
      await Promise.all(
        Array.from({ length: SESSIONS }, (_, i) =>
          client.call("orchestration.start", { project, prompt: `Round ${round} task ${i + 1}`, solo: true }),
        ),
      );
      await untilAllRest(client, project, SESSIONS * round);
      const rss = await settledRssMb(daemon.pid);
      if (rss !== null) afterRound.push(rss);
    }

    const rest = await atRest(page, REST_MS);
    const cpuStart = cpuSeconds(daemon.pid);
    await new Promise((done) => setTimeout(done, REST_MS));
    const cpuEnd = cpuSeconds(daemon.pid);
    const heap = await page.evaluate(
      () => (performance as unknown as { memory?: { usedJSHeapSize: number } }).memory?.usedJSHeapSize ?? null,
    );

    const first = afterRound[0];
    const last = afterRound.at(-1);
    report("soak.rss_per_session_mb", before !== null && first !== undefined ? (first - before) / SESSIONS : null);
    report(
      "soak.rss_growth_per_round_mb",
      first !== undefined && last !== undefined && ROUNDS > 1 ? (last - first) / (ROUNDS - 1) : null,
    );
    report("soak.idle_frames_per_s", rest.frames);
    report("soak.idle_mutations_per_s", rest.mutations);
    report(
      "soak.daemon_idle_cpu_pct",
      cpuStart !== null && cpuEnd !== null ? ((cpuEnd - cpuStart) * 100_000) / REST_MS : null,
    );
    report("soak.ui_js_heap_mb", heap === null ? null : heap / 1024 / 1024);
  } finally {
    client.close();
    await daemon.stop();
  }
});
