// The new window (redesign C: list, centre, side) with data that breaks layouts:
//
//   just ux tests/e2e/ux/harsh-list.ts --fixtures harsh
//
// 56 tasks, some with 240-character titles without a space, a 50-character
// project name, a project of 1,600 files, a task split into eight parts with
// long names, two tasks waiting on a 400-character command, a review of 31
// files with one of 3,000 lines, a conversation of sixty entries. Every screen
// is measured at 1100x700 and 1440x900 in dark and light with the checks of
// harsh-kit.ts, plus: the list does not move when a task opens or an approval
// is answered, and nothing blocks the page for long (opening a task, scrolling
// the list, a long conversation or a huge diff).
//
// Findings go to <out>/findings.json and the session log, screenshots to
// <out>/<size>-<theme>-<screen>.png. Not part of `just e2e` or its budget.

import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { shortScrollEnds } from "../scroll-end.ts";
import { call, type Finding, measure, type Page, report, title, until } from "./harsh-kit.ts";
import type { Session } from "./run.ts";

const SIZES = [
  { width: 1100, height: 700 },
  { width: 1440, height: 900 },
] as const;

/** The new window's islands: what nothing may spill out of. */
const ISLANDS =
  "header.bar, .list.island, [data-testid=centre], aside[data-testid=side], [data-testid=side-over], [role=dialog], .popover";

/** A block of the page's main thread longer than this is jank. */
const LONG_TASK_MS = 200;

/** A 240-character title with a path that has no space to break at. */
function longTitle(n: number): string {
  const path =
    "packages/customer-portal-billing-integration/src/components/settings/notifications/very-long-component-name/";
  return `Item ${n}: ${path.repeat(3)}`.slice(0, 240);
}

type Pending = { id: string; session: string; cwd?: string; tool: string };
type Started = { workers: { session: string }[] };
type Info = { id: string; status: { state: string } };

/** Starts the tasks over the protocol, as another client would. */
async function seed(session: Session, project: string): Promise<void> {
  const { url } = session;
  await call(url, "agents.set_limit", { limit: 8 });
  const pending = async (): Promise<Pending[]> => (await call(url, "permissions.pending")) as Pending[];
  // The one to review: allow its command, then 30 more files in its copy, one of them huge.
  const review = (await call(url, "orchestration.start", {
    project,
    prompt: title("Harsh review", 1),
    solo: true,
    access: "ask_first",
  })) as Started;
  const worker = review.workers[0]?.session ?? "";
  let cwd = "";
  for (const tool of ["Bash", "Write"]) {
    const request = await until(
      `${tool} approval`,
      async () => (await pending()).find((p) => p.session === worker && p.tool === tool),
      tool === "Write" ? 3000 : 15000,
    ).catch(() => undefined);
    if (!request) continue;
    cwd = request.cwd ?? cwd;
    await call(url, "permissions.answer", { id: request.id, decision: "allow" });
  }
  // Without an approval there is no copy's folder: writing anyway went into the folder `just ux` ran in.
  if (!cwd) throw new Error("the review task asked nothing, so its copy is unknown");
  for (let i = 0; i < 29; i++) {
    const path = join(
      cwd,
      `packages/customer-portal-billing-integration-${String(i).padStart(2, "0")}/src/components/settings/notifications/very-long-component-name-${i}.svelte`,
    );
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, `<p>${i}</p>\n<p>changed by the agent, line ${i}</p>\n`);
  }
  const huge = Array.from({ length: 3000 }, (_, i) =>
    i % 50 === 0
      ? `export const row${i} = "${"a-very-long-generated-identifier-without-any-space-".repeat(8)}";`
      : `export const row${i} = { id: ${i}, name: "row ${i}", enabled: ${i % 2 === 0} };`,
  );
  mkdirSync(join(cwd, "src/generated"), { recursive: true });
  writeFileSync(join(cwd, "src/generated/huge-schema-dump.ts"), `${huge.join("\n")}\n`);
  session.note(`review copy ${cwd}`);

  // Fifty finished tasks: they answer once and are stopped, eight at a time to stay under the limit.
  for (let batch = 0; batch < 50; batch += 8) {
    const ids: string[] = [];
    for (let i = batch; i < Math.min(batch + 8, 50); i++) {
      const prompt = i % 7 === 3 ? longTitle(i + 1) : title("Item", i + 1);
      const task = (await call(url, "orchestration.start", {
        project,
        prompt,
        solo: true,
        access: "ask_first",
      })) as Started;
      ids.push(task.workers[0]?.session ?? "");
    }
    await until("finished items", async () => {
      const list = (await call(url, "agents.list", { project })) as Info[];
      return ids.every((id) => list.find((s) => s.id === id)?.status.state === "idle") ? true : undefined;
    });
    for (const id of ids) await call(url, "agents.stop", { session: id });
  }
  // A task through the Coordinator in eight parts with long names; each writes its notes and asks for review.
  await call(url, "orchestration.start", {
    project,
    prompt: title("Split", 1),
    limits: { max_workers: 8, budget_micro_usd: null },
  });
  // Tasks that wait for an approval of a 400-character command.
  for (let i = 0; i < 2; i++)
    await call(url, "orchestration.start", { project, prompt: title("Harsh", i + 2), solo: true, access: "ask_first" });
  // A long conversation, and a task that keeps working.
  const long = (await call(url, "orchestration.start", {
    project,
    prompt: title("Long", 1),
    solo: true,
    access: "ask_first",
  })) as Started;
  const reader = long.workers[0]?.session ?? "";
  // Its twenty reads ask first where there is no sandbox.
  await until(
    "the long conversation",
    async () => {
      for (const p of await pending())
        if (p.session === reader) await call(url, "permissions.answer", { id: p.id, decision: "allow" });
      const list = (await call(url, "agents.list", { project })) as Info[];
      return list.find((s) => s.id === reader)?.status.state === "idle" ? true : undefined;
    },
    30000,
  );
  await call(url, "orchestration.start", { project, prompt: title("Stream", 1), solo: true, access: "ask_first" });
  await until("two approvals", async () => ((await pending()).length >= 2 ? true : undefined), 30000);
  const list = (await call(url, "agents.list", { project })) as Info[];
  session.note(`seeded ${list.length} sessions`);
}

/** Where the list, its first row and the centre are. */
async function anchors(page: Page): Promise<Record<string, string>> {
  return page.evaluate(() => {
    const at: Record<string, string> = {};
    const pick: [string, string][] = [
      ["list", "nav[aria-label=Tasks]"],
      ["first row", "nav[aria-label=Tasks] [data-row]"],
      ["centre", "[data-testid=centre-place]"],
    ];
    for (const [key, selector] of pick) {
      const r = document.querySelector(selector)?.getBoundingClientRect();
      if (r) at[key] = `${Math.round(r.left)},${Math.round(r.top)} ${Math.round(r.width)}x${Math.round(r.height)}`;
    }
    return at;
  });
}

function moved(before: Record<string, string>, after: Record<string, string>): string[] {
  return Object.keys(before)
    .filter((k) => after[k] !== undefined && after[k] !== before[k])
    .map((k) => `${k} ${before[k]} -> ${after[k]}`);
}

/** The page's main-thread blocks since the last call, longest first. */
async function longTasks(page: Page): Promise<number[]> {
  return page.evaluate(() => {
    const w = window as unknown as { longTasks?: number[] };
    const out = [...(w.longTasks ?? [])].sort((a, b) => b - a);
    w.longTasks = [];
    return out;
  });
}

/** Scrolls `selector` from top to bottom in steps, a frame apart, as a wheel would. */
async function scrollThrough(page: Page, selector: string): Promise<boolean> {
  return page.evaluate(async (selector) => {
    const el = document.querySelector(selector);
    if (!el || el.scrollHeight <= el.clientHeight) return false;
    const frame = (): Promise<void> => new Promise((r) => requestAnimationFrame(() => r()));
    // A conversation that keeps its end (kit/end-box) counts scrollTop from its end, 0 there.
    const reverse = (el as HTMLElement).style.flexDirection === "column-reverse";
    const gap = (): number => (reverse ? -el.scrollTop : el.scrollHeight - el.scrollTop - el.clientHeight);
    el.scrollTop = -el.scrollHeight;
    await frame();
    while (gap() > 1) {
      const before = el.scrollTop;
      el.scrollTop += el.clientHeight * 0.8;
      await frame();
      if (el.scrollTop === before) break;
    }
    return true;
  }, selector);
}

export default async function harshList(session: Session): Promise<void> {
  const root = session.roots.harsh;
  if (!root) throw new Error("run with --fixtures harsh");
  const project = ((await call(session.url, "projects.add", { root })) as { id: string }).id;
  await seed(session, project);
  const out = dirname(await session.shot("seeded"));
  const found: Finding[] = [];

  for (const scheme of ["dark", "light"] as const) {
    for (const size of SIZES) {
      const context = await session.browser.newContext({ viewport: size, colorScheme: scheme });
      await context.addInitScript((id) => {
        localStorage.setItem("ovra.project", id);
        const w = window as unknown as { longTasks: number[] };
        w.longTasks = [];
        new PerformanceObserver((list) => {
          for (const entry of list.getEntries()) w.longTasks.push(Math.round(entry.duration));
        }).observe({ type: "longtask", buffered: false });
      }, project);
      const page = await context.newPage();
      page.on("pageerror", (e) => found.push({ screen: "page", check: "page-error", what: e.message }));
      const tag = `${size.width}-${scheme}`;
      const screen = async (label: string): Promise<void> => {
        await page.waitForTimeout(400);
        await page.screenshot({ path: join(out, `${tag}-${label}.png`) });
        for (const f of await measure(page, ISLANDS)) found.push({ screen: `${tag}-${label}`, ...f });
        for (const e of await page.evaluate(shortScrollEnds))
          found.push({
            screen: `${tag}-${label}`,
            check: "scroll-end",
            what: `${e.where}: ${e.room}px after ${e.last}, takes ${e.need}`,
          });
      };
      /** Records the main thread's blocks since the last check as jank of `what`. */
      const jank = async (label: string, what: string): Promise<void> => {
        const blocks = (await longTasks(page)).filter((ms) => ms >= LONG_TASK_MS);
        if (blocks.length)
          found.push({ screen: `${tag}-${label}`, check: "jank", what: `${what}: blocked ${blocks.join(", ")} ms` });
      };
      const list = page.getByRole("navigation", { name: "Tasks" });
      const row = (text: string) => list.locator("[data-row]").filter({ hasText: text }).first();
      const centre = page.getByTestId("centre-place");
      /** Opens a task from its row and records how long the page was blocked doing it. */
      const open = async (label: string, text: string): Promise<void> => {
        await longTasks(page);
        // A finished task sits under its block's "N done" fold: open the folds that are shut.
        if (!(await row(text).isVisible()))
          for (const fold of await list.locator("[data-row^='done:'][aria-expanded=false]").all()) await fold.click();
        await row(text).click();
        await centre.getByRole("heading").filter({ hasText: text }).first().waitFor({ timeout: 10000 });
        await jank(label, `opening "${text}"`);
      };
      try {
        await page.goto(session.url);
        await row("Harsh review 1:").waitFor({ timeout: 20000 });
        session.note(`${tag}: ${await list.locator("[data-row]").count()} rows`);
        await jank("load", "loading the window");
        await screen("coordinator");
        const start = await anchors(page);

        // The whole list, scrolled to its end.
        await longTasks(page);
        if (await scrollThrough(page, "nav[aria-label=Tasks] .body")) await jank("list-end", "scrolling the list");
        await screen("list-end");

        // "Tell the Coordinator" over the window.
        await page.keyboard.press("Alt+KeyN");
        await page.waitForTimeout(200);
        await screen("quick");
        await page.keyboard.press("Escape");

        // The task in eight parts, then its changes beside it.
        await open("split", "Split 1:");
        await screen("split");
        await page.getByTestId("centre-side").click();
        await page.getByTestId("side").waitFor();
        await screen("split-side");
        await page.getByRole("button", { name: "Hide the side" }).click();

        // A task waiting for its 400-character command.
        await open("approval", "Harsh 2:");
        await centre
          .getByRole("button", { name: /^Allow once/ })
          .first()
          .waitFor();
        await screen("approval");
        for (const m of moved(start, await anchors(page)))
          found.push({ screen: `${tag}-approval`, check: "moves", what: m });

        // The result of 31 files, one of 3,000 lines: beside the task, then over half and the whole window.
        await open("review", "Harsh review 1:");
        await screen("review");
        await page.getByTestId("centre-side").click();
        const side = page.getByTestId("side");
        await side.waitFor();
        await side
          .getByText(/huge-schema-dump/)
          .first()
          .click({ timeout: 10000 })
          .catch(() => session.note(`${tag}: no huge file in the side`));
        await page.waitForTimeout(300);
        await jank("review-side", "showing the huge diff");
        await screen("review-side");
        await page.keyboard.press("ControlOrMeta+Shift+Enter");
        const over = page.getByTestId("side-over");
        await over.waitFor();
        await page.waitForTimeout(200);
        await longTasks(page);
        const diff = await over.evaluate((el) => {
          const scrollers = [...el.querySelectorAll("*")].filter(
            (e) => e.scrollHeight > e.clientHeight + 200 && /auto|scroll/.test(getComputedStyle(e).overflowY),
          );
          const biggest = scrollers.sort((a, b) => b.scrollHeight - a.scrollHeight)[0];
          biggest?.setAttribute("data-harsh-scroll", "");
          return biggest !== undefined;
        });
        if (diff && (await scrollThrough(page, "[data-harsh-scroll]"))) await jank("review-full", "scrolling the diff");
        await screen("review-full");
        /** Esc steps back from the side lying over the window. */
        const stepBack = async (label: string): Promise<void> => {
          await page.keyboard.press("Escape");
          if (await over.isVisible().catch(() => false)) {
            found.push({ screen: `${tag}-${label}`, check: "esc-ignored", what: "Esc left the side over the window" });
            await over.getByRole("button", { name: /^Back to/ }).click();
            if (await over.isVisible().catch(() => false)) await over.getByRole("button", { name: /^Back to/ }).click();
          }
        };
        await stepBack("review-full");
        // The project's files and the activity log, over the whole window.
        for (const label of ["files", "activity"] as const) {
          await page.keyboard.press("ControlOrMeta+Shift+Enter");
          await page.getByTestId(`side-tab-${label}`).click();
          await page.waitForTimeout(300);
          await screen(label);
          await stepBack(label);
        }
        await page.getByRole("button", { name: "Hide the side" }).click();

        // Sixty entries of conversation.
        await open("long", "Long 1:");
        await screen("long");
        await longTasks(page);
        if (await scrollThrough(page, "[data-testid=centre-place] [data-testid=centre-body]"))
          await jank("long", "scrolling the conversation");
        await screen("long-end");

        // Back on the Coordinator: the list is where it was.
        await row("Coordinator").click();
        await page.waitForTimeout(200);
        for (const m of moved(start, await anchors(page)))
          found.push({ screen: `${tag}-coordinator-after`, check: "moves", what: m });
      } catch (err) {
        await page.screenshot({ path: join(out, `${tag}-failure.png`) });
        throw err;
      }
      await context.close();
    }
  }
  report(session, out, found);
}
