// How smoothly the window scrolls: frame times while a wheel scrolls the
// places that get long.
//
//   just ux tests/e2e/ux/smooth.ts --fixtures harsh [--browser webkit] [--runs 3]
//     [--only coordinator,diff] [--trace]
//
// Seeds 51 tasks, a Coordinator conversation, a task conversation of 360 entries of Markdown with code and
// tables ("Scroll" in the fake agent) and 30 changed files in the project,
// one of 3,000 lines, then scrolls
// with the mouse wheel, top to bottom and back, a wheel step every ~16 ms:
//
//   coordinator   a Coordinator conversation of twenty long answers with
//                 wide tables, from its end up to its start; then
//                 coordinator-trackpad: six trackpad flicks up from the end and back
//   list          the task list
//   conversation  the 360-entry conversation, from its end up to its start
//                 (it draws the last 60 and adds earlier ones on the way up),
//                 and conversation-trackpad as above
//   arriving      the same conversation while a new answer arrives every 100 ms
//   diff          the project's 3,000-line new file in Changes, over the whole window
//   review        a task's review of a new file of 3,000 lines ("Huge" in the fake
//                 agent), in its Changes over the whole window
//
// For each it reports frame time p50/p95/p99/max, dropped frames (a frame
// is 16.7 ms; a 50 ms gap drops two), freezes (gaps of 50 ms and more),
// shifts (what is on screen moved against the wheel or leapt, as when
// content above it changes size),
// and in Chromium the long animation frames with the scripts that made
// them. WebKit (the engine of the macOS app) has no long-frame API, so only
// frame times there. Results go to <out>/smooth.json and <out>/smooth.md.
// --only measures (and seeds) just the places named; --trace saves
// Chromium's trace of each place to <out>/trace-<place>.json, to open in the
// Performance panel of Chrome's DevTools.
// Not part of `just e2e` or its budget: frame times depend on the machine,
// so compare runs on one machine, before and after a change.

import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { call, type Page, title, until } from "./harsh-kit.ts";
import type { Session } from "./run.ts";

/** A frame at 60 Hz. */
const FRAME_MS = 1000 / 60;
/** A gap this long or longer is a freeze a person sees. */
const FREEZE_MS = 50;

type Script = { where: string; ms: number };
type Recorded = {
  frames: number[];
  loafs: { ms: number; blocking: number; layout: number; scripts: Script[] }[];
  jumps: number[];
  /** The first shifts, where they happened. */
  events: { px: number; dir: number; top: number; height: number }[];
  nodes: number;
};
export type Result = {
  place: string;
  /** The box that scrolled. */
  scroller?: string;
  /** The first shifts, where they happened. */
  events?: Recorded["events"];
  /** Elements in the scroller at the end. */
  nodes: number;
  frames: number;
  p50: number;
  p95: number;
  p99: number;
  max: number;
  dropped: number;
  freezes: number;
  /** Frames where what is on screen moved against the wheel or leapt, and the biggest such move in px. */
  jumps: number;
  jumpMax: number;
  /** Chromium only: long animation frames, and their milliseconds in scripts and in style/layout/paint. */
  long: number;
  longScript: number;
  longLayout: number;
  /** Chromium only: the scripts that ran longest inside long frames. */
  scripts: Script[];
};

/**
 * Installs the recorder: between start(scroller) and stop() it keeps each
 * frame's gap, the long animation frames, and the frames where what sits in
 * the scroller's middle moved against the wheel or leapt.
 */
function recorder(): void {
  type Loaf = PerformanceEntry & {
    blockingDuration: number;
    renderStart: number;
    styleAndLayoutStart: number;
    scripts: {
      duration: number;
      invoker: string;
      sourceURL: string;
      sourceFunctionName: string;
      sourceCharPosition: number;
    }[];
  };
  type W = { smooth: { dir: number; start: (s: string) => void; stop: () => Recorded } };
  const w = window as unknown as W;
  /** Further than this in one frame is a leap, not a scroll: a fast flick moves less. (Runs in the page: no outer names.) */
  const LEAP_PX = 400;
  let on = false;
  let last = 0;
  let rec: Recorded = { frames: [], loafs: [], jumps: [], events: [], nodes: 0 };
  let scroller: Element | null = null;
  let seen: { el: Element; top: number } | undefined;
  const middle = (): { el: Element; top: number } | undefined => {
    if (!scroller) return undefined;
    const r = scroller.getBoundingClientRect();
    const el = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
    return el && scroller.contains(el) ? { el, top: el.getBoundingClientRect().top } : undefined;
  };
  const tick = (t: number): void => {
    if (!on) return;
    if (last) rec.frames.push(t - last);
    last = t;
    // What sits in the middle moves the way the wheel sends it: up while it scrolls down, down while
    // it scrolls up, never further in one frame than a fast flick. A move the other way, or a leap,
    // is content shifting under the person's eyes: a jerk even when no frame is late. It is followed
    // until it leaves the box: a hit test each frame would cost more than the page.
    if (seen?.el.isConnected && scroller) {
      const top = seen.el.getBoundingClientRect().top;
      const moved = top - seen.top;
      if (moved * w.smooth.dir > 2 || Math.abs(moved) > LEAP_PX) {
        rec.jumps.push(Math.round(Math.abs(moved)));
        if (rec.events.length < 60)
          rec.events.push({
            px: Math.round(moved),
            dir: w.smooth.dir,
            top: Math.round(scroller.scrollTop),
            height: scroller.scrollHeight,
          });
      }
      const box = scroller.getBoundingClientRect();
      seen = top > box.top && top < box.bottom ? { el: seen.el, top } : middle();
    } else seen = middle();
    requestAnimationFrame(tick);
  };
  if (PerformanceObserver.supportedEntryTypes?.includes("long-animation-frame"))
    new PerformanceObserver((list) => {
      if (!on) return;
      for (const e of list.getEntries() as Loaf[])
        rec.loafs.push({
          ms: Math.round(e.duration),
          blocking: Math.round(e.blockingDuration),
          // Style, layout and paint: from the frame's style and layout start to its end.
          layout: e.styleAndLayoutStart ? Math.round(e.startTime + e.duration - e.styleAndLayoutStart) : 0,
          scripts: e.scripts.map((s) => ({
            where: `${s.sourceFunctionName || s.invoker} ${s.sourceURL.split("/").pop()}:${s.sourceCharPosition}`,
            ms: Math.round(s.duration),
          })),
        });
    }).observe({ type: "long-animation-frame", buffered: false });
  w.smooth = {
    dir: 1,
    start: (selector) => {
      rec = { frames: [], loafs: [], jumps: [], events: [], nodes: 0 };
      scroller = document.querySelector(selector);
      seen = undefined;
      last = 0;
      on = true;
      requestAnimationFrame(tick);
    },
    stop: () => {
      on = false;
      rec.nodes = scroller?.querySelectorAll("*").length ?? 0;
      return rec;
    },
  };
}

function pick(sorted: number[], q: number): number {
  if (!sorted.length) return 0;
  return sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))] as number;
}

function summarize(place: string, rec: Recorded): Result {
  const sorted = [...rec.frames].sort((a, b) => a - b);
  const r = (n: number): number => Math.round(n * 10) / 10;
  const scripts = new Map<string, number>();
  for (const l of rec.loafs) for (const s of l.scripts) scripts.set(s.where, (scripts.get(s.where) ?? 0) + s.ms);
  return {
    place,
    nodes: rec.nodes,
    frames: sorted.length,
    p50: r(pick(sorted, 0.5)),
    p95: r(pick(sorted, 0.95)),
    p99: r(pick(sorted, 0.99)),
    max: r(sorted.at(-1) ?? 0),
    dropped: rec.frames.reduce((n, dt) => n + Math.max(0, Math.round(dt / FRAME_MS) - 1), 0),
    freezes: rec.frames.filter((dt) => dt >= FREEZE_MS).length,
    jumps: rec.jumps.length,
    jumpMax: Math.max(0, ...rec.jumps),
    long: rec.loafs.length,
    longScript: rec.loafs.reduce((n, l) => n + l.scripts.reduce((m, x) => m + x.ms, 0), 0),
    longLayout: rec.loafs.reduce((n, l) => n + l.layout, 0),
    scripts: [...scripts.entries()]
      .sort((a, b) => b[1] - a[1])
      .slice(0, 6)
      .map(([where, ms]) => ({ where, ms })),
  };
}

/**
 * Wheels `scroller` from where it is to its end in `direction` (1 down, -1 up),
 * a step every ~16 ms. Stops at the end or after `maxSteps`.
 */
async function wheel(page: Page, scroller: string, direction: 1 | -1, maxSteps = 400): Promise<void> {
  await page.evaluate((d) => {
    (window as unknown as { smooth: { dir: number } }).smooth.dir = d;
  }, direction);
  const box = await page.locator(scroller).first().boundingBox();
  if (!box) throw new Error(`no ${scroller}`);
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  let still = 0;
  let before = -1;
  for (let i = 0; i < maxSteps; i++) {
    await page.mouse.wheel(0, 100 * direction);
    await page.waitForTimeout(16);
    if (i % 8 !== 7) continue;
    const top = await page
      .locator(scroller)
      .first()
      .evaluate((el) => Math.round(el.scrollTop));
    still = top === before ? still + 1 : 0;
    before = top;
    // Two checks without a move: at the end (an earlier-messages load moves it again).
    if (still >= 2) break;
  }
}

/**
 * Trackpad flicks over `scroller` in `direction`: each starts with small
 * steps (a few px, as a finger starts), speeds up and coasts to a stop the
 * way momentum scrolling does, with a short rest between flicks.
 */
async function flicks(page: Page, scroller: string, direction: 1 | -1, count: number): Promise<void> {
  await page.evaluate((d) => {
    (window as unknown as { smooth: { dir: number } }).smooth.dir = d;
  }, direction);
  const box = await page.locator(scroller).first().boundingBox();
  if (!box) throw new Error(`no ${scroller}`);
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  for (let f = 0; f < count; f++) {
    const steps = [1, 2, 3, 5, 8, 12, 18, 24, 30, 34];
    for (let v = 34; v > 1; v *= 0.9) steps.push(Math.round(v));
    for (const dy of steps) {
      await page.mouse.wheel(0, dy * direction);
      await page.waitForTimeout(8);
    }
    await page.waitForTimeout(250);
  }
}

/** Marks the tallest box that scrolls in `within` (or `within` itself) as [data-smooth]. */
async function mark(page: Page, within: string): Promise<string> {
  const found = await page.evaluate((within) => {
    for (const e of document.querySelectorAll("[data-smooth]")) e.removeAttribute("data-smooth");
    const root = document.querySelector(within);
    if (!root) return false;
    const scrollers = [root, ...root.querySelectorAll("*")].filter(
      (e) => e.scrollHeight > e.clientHeight + 200 && /auto|scroll/.test(getComputedStyle(e).overflowY),
    );
    const biggest = scrollers.sort((a, b) => b.scrollHeight - a.scrollHeight)[0];
    biggest?.setAttribute("data-smooth", "");
    if (!biggest) return "";
    const label = biggest.getAttribute("aria-label") ?? biggest.getAttribute("data-testid") ?? "";
    return `${biggest.tagName.toLowerCase()}.${[...biggest.classList].join(".")} "${label}"`;
  }, within);
  if (!found) throw new Error(`nothing scrolls in ${within}`);
  return found;
}

/**
 * Scrolls the tallest scroller in `within` to its end and back with the wheel
 * (or, with `trackpad`, six flicks away and six back) and records it as `place`.
 */
async function measure(
  page: Page,
  place: string,
  within: string,
  first: 1 | -1 = 1,
  trackpad = false,
): Promise<Result> {
  await page.waitForTimeout(300);
  const what = await mark(page, within);
  const scroller = "[data-smooth]";
  await page.evaluate(
    (s) => (window as unknown as { smooth: { start: (s: string) => void } }).smooth.start(s),
    scroller,
  );
  if (trackpad) {
    await flicks(page, scroller, first, 6);
    await flicks(page, scroller, first === 1 ? -1 : 1, 6);
  } else {
    await wheel(page, scroller, first);
    await wheel(page, scroller, first === 1 ? -1 : 1);
  }
  const rec = await page.evaluate(() => (window as unknown as { smooth: { stop: () => Recorded } }).smooth.stop());
  return { ...summarize(place, rec), scroller: what, events: rec.events };
}

function table(results: Result[]): string {
  const rows = results.map(
    (r) =>
      `| ${r.place} | ${r.nodes} | ${r.frames} | ${r.p50} | ${r.p95} | ${r.p99} | ${r.max} | ${r.dropped} | ${r.freezes} | ${r.jumps} (${r.jumpMax} px) | ${r.long} (${r.longScript} / ${r.longLayout}) |`,
  );
  return [
    "| place | elements | frames | p50 ms | p95 ms | p99 ms | max ms | dropped | freezes | shifts | long frames (script / layout ms) |",
    "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
    ...rows,
  ].join("\n");
}

/**
 * A Coordinator conversation shaped like a real one that felt jerky: wide
 * tables with long cells, headings, lists and inline code. The fake
 * Coordinator answers a question with the question itself, so each goes in
 * as one and comes back as an answer of the same size.
 */
const COORDINATOR = [
  'Two tasks, both from the tracker: CR-4 is about decimal amounts of supplements and CR-5 about the paywall. Below is what each agent does.\n\n| Task | What it is about | State |\n|---|---|---|\n| "Set up the CR tasks" | Leads the work. Splits which files each agent takes, so no two agents edit the same files. | Working. Waits until CR-4 frees its wide claim on the whole tests folder `App/AppTests/Tests/**`. |\n| "Fetch CR-4 and CR-5 issues" | Downloaded the texts of both issues from the tracker. | Done, waits for you |\n| "CR-4 supplement two-decimal amounts" | Lets the person type and see a supplement amount with two decimals. | Working |\n| "CR-5 paywall: see other plans" | Adds a way to see the other plans on the paywall. Tests in their own file `App/AppTests/Tests/PaywallPlanVisibilityTests.swift`. | Done, waits for you. The changes are in its copy, not yet in the project. |\n\nOne thing needs you now: look at the result of "CR-5 paywall: see other plans" and decide whether to keep it.',
  'Two things need you. Everything else is done and only waits for your look.\n\n**Needs you**\n\n| Task | What waits | What to do |\n|---|---|---|\n| "Set up the CR tasks" | Changes wait for Keep or Discard | The agent says only 10 of the 14 files of design-check came into the project, and without the other four it does not build. Check which files are missing before Keep. |\n| "Check and archive supplement-two-decimals" | A question: did you check the rest of items 5.2 by hand | Only you can answer, in the task itself. Recommended: "No, do not archive, leave it open". |\n\nAbout the second question: the change is already archived (`openspec/changes/archive/2026-12-04-supplement-two-decimals/`). Its `tasks.md:27-43` marks all eight hand checks of 5.2, though the task saw only two marked.\n\n**Done and waiting for you**\n\n- "Fetch CR-4 and CR-5 issues"\n- "CR-4 supplement two-decimal amounts"\n- "CR-5 paywall: see other plans"\n- "Add CR-4 and CR-5 to the plan"\n- "Design check: paywall, nutrition"\n- "Manual simulator pass: CR-4, CR-5"\n- "Fix CR-5 change-plan Weekly visibility"\n- "Rewrite BuySubscriptionScreen doc comment"\n\nIn git: branch `development`, in step with origin, 28 changes not committed.',
  'No task works now and none failed. All are stopped. The project does not build now: 10 of the 14 files of design-check came in, four are missing.\n\n**What needs you**\n\n| What | What to do |\n|---|---|\n| Four files of design-check | Allow moving them into the project, or press Keep in that task. The agent refused to touch the main folder because my retelling of your message is not your permission. |\n| The question on supplement-two-decimals (CR-4) | Answer in the task itself. Recommended: "No, do not archive, leave it open". If you did not check the other six items of 5.2 by hand, the archive and marks in `openspec/changes/archive/2026-12-04-supplement-two-decimals/tasks.md` must be rolled back. |\n\n**What I can do without you**\n\n- Answer questions on the code, git and tasks, search the project, write drafts: a commit message, a tracker comment and so on.\n- Go on with a stopped task or start a new one, only when you ask. For example: "run the tests without a filter on both targets" (`tasks.md:26`).\n\n**What I cannot do**\n\n- Press Keep or Discard, move files, commit anything.\n- Answer a question for you.',
  'CR-4 is archived. CR-5 (paywall) is still open: item 5.7 holds it, and it needs your decision. Everything is in the working copy, not committed: 28 changed files on `development`, plus new folders in `openspec/`.\n\n## What needs you\n\n| What | State | What to do |\n|---|---|---|\n| CR-5, item 5.7 (Settings, Manage subscription, Change plan) | Both cards are there from the first frame, there is no "See other plans" button, nothing comes late. The "Current plan" mark and the small print about changing plans could not be seen because the store did not load prices. An account on Annual was not checked (`openspec/changes/paywall-weekly-behind-other-plans/tasks.md:119`) | Decide: check on a device with a sandbox account, or record what was not seen as knowingly put off. |\n| CR-5, item 4.1 | Lines for `../product-docs/contracts/localization/strings.csv` are ready (`tasks.md:80`) | Put them into product-docs and hand the Norwegian texts to translation |\n| The question from "Check and archive supplement-two-decimals" | It looks out of date. The archive `tasks.md:27-44` marks all 8 steps as checked by you, and the run without a filter on both targets is green too (`tasks.md:26`) | Only you can answer, in the task itself. |\n\n## What is done\n\n- CR-4 "supplement-two-decimals": code, tests (39 in `SupplementAmountTests`) and hand checks are there, the change is archived.\n- CR-5: logic, screen, strings and tests (`PaywallPlanVisibilityTests`) are ready, both targets green. Hand items 5.1 to 5.6, 5.9 and 5.10 are marked.\n\n## Stopped\n\nThe other tasks are stopped, none failed. Their work on CR-4 and CR-5 is already in the working copy.',
  'CR-4 and CR-5 are both archived, `openspec/PLAN.md` shows it (`openspec/PLAN.md:1214`). Only `add-app-check` is still open in `openspec/changes/`, and it has nothing to do with the CRs. The main thing left: nothing is committed yet. 29 changed files on `development`, and the branch matches `origin` so far.\n\n## What needs you\n\n| What | What to do |\n|---|---|\n| Commit | CR-4, CR-5, both archives and `PLAN.md` are in the working copy, not committed. They need a commit. |\n| CR-5, item 4.1: strings | The lines are ready in `openspec/changes/archive/2026-12-04-paywall-weekly-behind-other-plans/tasks.md:86-99`. Put them into `../product-docs/contracts/localization/strings.csv`, remove the key `subscription_trial_section_title` and hand the Norwegian texts to translation. |\n| "Set up the CR tasks", "Design check: paywall, nutrition", "Check and archive supplement-two-decimals" | All three wait for you. The CR work is already in the project, so they can be closed. |\n\n## Handed to QA (your decision)\n\n- 5.7, Change plan: on a build with real store products check the "Current plan" mark, the small print about changing plans and an account on Annual (`tasks.md:119-127`).\n- 5.8: check the Norwegian "See other plans" button (`tasks.md:128`).',
];

type Info = { id: string; status: { state: string } };
type Started = { workers: { session: string }[] };

/** Waits until `session` is idle, allowing what it asks on the way. */
async function idle(url: string, project: string, session: string): Promise<void> {
  await until(
    `${session} idle`,
    async () => {
      for (const p of (await call(url, "permissions.pending")) as { id: string; session: string }[])
        if (p.session === session) await call(url, "permissions.answer", { id: p.id, decision: "allow" });
      const list = (await call(url, "agents.list", { project })) as Info[];
      return list.find((s) => s.id === session)?.status.state === "idle" ? true : undefined;
    },
    60000,
  );
}

/** Fifty finished tasks, 29 changed files and a new one of 3,000 lines in the project, and the long conversation. */
async function seed(root: string, url: string, project: string, want: (place: string) => boolean): Promise<string> {
  await call(url, "agents.set_limit", { limit: 8 });
  for (let batch = 0; want("list") && batch < 50; batch += 8) {
    const ids: string[] = [];
    for (let i = batch; i < Math.min(batch + 8, 50); i++) {
      const task = (await call(url, "orchestration.start", {
        project,
        prompt: title("Item", i + 1),
        solo: true,
      })) as Started;
      ids.push(task.workers[0]?.session ?? "");
    }
    for (const id of ids) await idle(url, project, id);
    for (const id of ids) await call(url, "agents.stop", { session: id });
  }
  for (let i = 0; i < 29; i++)
    writeFileSync(
      join(
        root,
        `packages/customer-portal-billing-integration-${String(i).padStart(2, "0")}/src/components/settings/notifications/very-long-component-name-${i}.svelte`,
      ),
      `<p>${i}</p>\n<p>changed, line ${i}</p>\n`,
    );
  const huge = Array.from({ length: 3000 }, (_, i) =>
    i % 50 === 0
      ? `export const row${i} = "${"a-very-long-generated-identifier-without-any-space-".repeat(8)}";`
      : `export const row${i} = { id: ${i}, name: "row ${i}", enabled: ${i % 2 === 0} };`,
  );
  mkdirSync(join(root, "src/generated"), { recursive: true });
  writeFileSync(join(root, "src/generated/huge-schema-dump.ts"), `${huge.join("\n")}\n`);
  const scroll = (await call(url, "orchestration.start", {
    project,
    prompt: "Scroll 1: a long answer",
    solo: true,
  })) as Started;
  const reader = scroll.workers[0]?.session ?? "";
  await idle(url, project, reader);
  if (want("review")) {
    const huge = (await call(url, "orchestration.start", {
      project,
      prompt: "Huge 1: a long review",
      solo: true,
    })) as Started;
    await idle(url, project, huge.workers[0]?.session ?? "");
  }
  // The Coordinator conversation, twice over: twenty long answers.
  for (let i = 0; want("coordinator") && i < 4; i++)
    for (const text of COORDINATOR) {
      const before = await said(url, project);
      await call(url, "coordinator.send", { project, text: `${text}\n\nRight?` });
      await until("the Coordinator's answer", async () =>
        (await said(url, project)) >= before + 2 ? true : undefined,
      );
    }
  return reader;
}

/** How many lines the Coordinator conversation has. */
async function said(url: string, project: string): Promise<number> {
  const thread = (await call(url, "coordinator.history", { project })) as { entries?: unknown[] };
  return thread.entries?.length ?? 0;
}

export default async function smooth(session: Session): Promise<void> {
  const root = session.roots.harsh;
  if (!root) throw new Error("run with --fixtures harsh");
  const arg = (name: string): string | undefined => {
    const at = process.argv.indexOf(name);
    return at < 0 ? undefined : process.argv[at + 1];
  };
  const runs = Number(arg("--runs")) || 1;
  const only = arg("--only")?.split(",");
  const want = (place: string): boolean => !only || only.includes(place);
  const trace = process.argv.includes("--trace");
  const { url } = session;
  const project = ((await call(url, "projects.add", { root })) as { id: string }).id;
  const reader = await seed(root, url, project, want);
  const out = dirname(await session.shot("smooth-seeded"));
  const engine = session.browser.browserType().name();
  const all: Result[][] = [];

  for (let run = 0; run < runs; run++) {
    const context = await session.browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme: "dark" });
    await context.addInitScript((id) => localStorage.setItem("ovra.project", id), project);
    await context.addInitScript(recorder);
    const page = await context.newPage();
    const results: Result[] = [];
    const list = page.getByRole("navigation", { name: "Tasks" });
    const row = (text: string) => list.locator("[data-row]").filter({ hasText: text }).first();
    const centre = page.getByTestId("centre-place");
    const open = async (text: string): Promise<void> => {
      await row(text).click();
      await centre.getByRole("heading").filter({ hasText: text }).first().waitFor({ timeout: 10000 });
    };
    const body = "[data-testid=centre-place]";
    /** Measures `place` when it is wanted; with --trace, Chromium's trace of it goes to <out>/trace-<place>.json. */
    const take = async (place: string, within: string, first: 1 | -1 = 1, trackpad = false): Promise<void> => {
      if (!want(place.replace(/-trackpad$/, ""))) return;
      const tracing = trace && engine === "chromium";
      if (tracing) await session.browser.startTracing(page, { path: join(out, `trace-${place}.json`) });
      results.push(await measure(page, place, within, first, trackpad));
      if (tracing) await session.browser.stopTracing();
    };
    try {
      await page.goto(url);
      // The Coordinator's conversation opens first, at its end.
      if (want("coordinator")) {
        await page.locator("[data-entry]").first().waitFor({ timeout: 20000 });
        await page.waitForTimeout(500);
        await take("coordinator", body, -1);
        await take("coordinator-trackpad", body, -1, true);
        await page.screenshot({ path: join(out, `smooth-${engine}-coordinator.png`) });
      }

      const over = page.getByTestId("side-over");
      // Finished tasks fold under "N done".
      if (["list", "conversation", "arriving", "diff"].some(want)) {
        const done = list.getByRole("button", { name: /\d+ done/ });
        await row("Scroll 1:").or(done).first().waitFor({ timeout: 20000 });
        if (await done.isVisible()) await done.click();
        await row("Scroll 1:").waitFor({ timeout: 20000 });
        await take("list", "nav[aria-label=Tasks] .body");

        await open("Scroll 1:");
        await page.waitForTimeout(500);
        await take("conversation", body, -1);
        await take("conversation-trackpad", body, -1, true);
        await page.screenshot({ path: join(out, `smooth-${engine}-conversation.png`) });

        // New answers every 100 ms while the person reads back.
        if (want("arriving")) {
          await call(url, "agents.send", { session: reader, text: "Go on" });
          await take("arriving", body, -1);
          await idle(url, project, reader);
        }

        // The 3,000-line new file in the project's changes, over the whole window.
        await page.getByTestId("centre-side").click();
        const side = page.getByTestId("side");
        await side.waitFor();
        await side.getByRole("button", { name: "Expand the side" }).click();
        await over.waitFor();
        await over.getByRole("tab", { name: /^Changes/ }).click();
        await over.getByRole("radio", { name: "Your project" }).click();
        await over
          .getByText(/huge-schema-dump/)
          .first()
          .click({ timeout: 10000 });
        await page.waitForTimeout(500);
        await take("diff", "[data-testid=side-over]");
        await page.screenshot({ path: join(out, `smooth-${engine}-diff.png`) });
        await over.getByRole("button", { name: /^(Collapse the side|Back to the task)/ }).click();
      }

      // A task's review of a 3,000-line new file, over the whole window.
      if (want("review")) {
        await open("Huge 1:");
        await page.getByTestId("centre-side").click();
        const sheet = page.getByTestId("side");
        await sheet.getByTestId("review-tab").waitFor();
        if (!(await over.isVisible())) await sheet.getByRole("button", { name: "Expand the side" }).click();
        await over.getByTestId("review-file").waitFor({ timeout: 10000 });
        await page.waitForTimeout(500);
        await take("review", "[data-testid=side-over]");
        await page.screenshot({ path: join(out, `smooth-${engine}-review.png`) });
      }
    } catch (err) {
      await page.screenshot({ path: join(out, `smooth-${engine}-failure.png`) });
      throw err;
    }
    await context.close();
    all.push(results);
    session.note(`smooth run ${run + 1}\n${table(results)}`);
  }

  // Of several runs, each place's run with the median p95.
  const best = (all[0] ?? []).map((r, i) => {
    const same = all.map((rs) => rs[i] as Result).sort((a, b) => a.p95 - b.p95);
    return same[Math.floor(same.length / 2)] ?? r;
  });
  writeFileSync(join(out, "smooth.json"), `${JSON.stringify({ engine, runs: all }, null, 2)}\n`);
  const scripts = best
    .filter((r) => r.scripts.length)
    .map((r) => `\n### ${r.place}\n\n${r.scripts.map((s) => `- ${s.ms} ms ${s.where}`).join("\n")}`)
    .join("\n");
  const md = `# Scrolling, ${engine}, ${runs} run(s)\n\n${table(best)}\n${scripts ? `\n## Scripts in long frames\n${scripts}\n` : ""}`;
  writeFileSync(join(out, "smooth.md"), md);
  console.log(md);
}
