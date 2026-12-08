// Room after the last item of whatever scrolls (owner, 2026-12-08: at the end
// of a scroll a clear gap says it is the end, not a view that froze):
//
//   just ux tests/e2e/ux/scroll-ends.ts --fixtures harsh
//
// Fills the window with long content (a Coordinator conversation of six long
// answers, a task conversation of forty messages, thirty tasks in the list, a
// project of 1,600 files) and opens each place that scrolls, at a short and a
// tall size: the Coordinator, a task, every side panel, the palette, the
// branch menu, every Settings group. Each is measured with scroll-end.ts.
// Findings go to <out>/findings.json and the session log, screenshots to
// <out>/<size>-<screen>.png. Not part of `just e2e` or its budget.

import { dirname, join } from "node:path";
import { shortScrollEnds } from "../scroll-end.ts";
import { call, type Finding, report, title, until } from "./harsh-kit.ts";
import type { Session } from "./run.ts";

const SIZES = [
  { width: 1100, height: 520 },
  { width: 1440, height: 900 },
] as const;

type Started = { workers: { session: string }[] };
type Info = { id: string; status: { state: string } };
type Pending = { id: string; session: string };

/** A long Coordinator answer: the fake Coordinator answers a question with itself. */
function question(n: number): string {
  const rows = Array.from({ length: 8 }, (_, i) => `| Item ${i} | Waits for a look at the result | Open it |`);
  return `Question ${n}: what is left?\n\n| What | State | What to do |\n|---|---|---|\n${rows.join("\n")}\n\nRight?`;
}

async function seed(session: Session, project: string): Promise<void> {
  const { url } = session;
  for (let n = 1; n <= 6; n++) await call(url, "coordinator.send", { project, text: question(n) });
  const long = (await call(url, "orchestration.start", {
    project,
    prompt: title("Long", 1),
    solo: true,
    access: "ask_first",
  })) as Started;
  const reader = long.workers[0]?.session ?? "";
  await until(
    "the long conversation",
    async () => {
      for (const p of (await call(url, "permissions.pending")) as Pending[])
        if (p.session === reader) await call(url, "permissions.answer", { id: p.id, decision: "allow" });
      const list = (await call(url, "agents.list", { project })) as Info[];
      return list.find((s) => s.id === reader)?.status.state === "idle" ? true : undefined;
    },
    30000,
  );
  // A list longer than the window: they wait for a place, which is enough to be listed.
  for (let i = 0; i < 30; i++)
    await call(url, "orchestration.start", { project, prompt: title("Item", i + 1), solo: true, access: "ask_first" });
}

export default async function scrollEnds(session: Session): Promise<void> {
  const root = session.roots.harsh;
  if (!root) throw new Error("run with --fixtures harsh");
  const project = ((await call(session.url, "projects.add", { root })) as { id: string }).id;
  await seed(session, project);
  const out = dirname(await session.shot("seeded"));
  const found: Finding[] = [];

  for (const size of SIZES) {
    const context = await session.browser.newContext({ viewport: size });
    await context.addInitScript((id) => localStorage.setItem("ovra.project", id), project);
    const page = await context.newPage();
    const tag = `${size.width}x${size.height}`;
    const screen = async (label: string): Promise<void> => {
      await page.waitForTimeout(300);
      await page.screenshot({ path: join(out, `${tag}-${label}.png`) });
      for (const e of await page.evaluate(shortScrollEnds))
        found.push({
          screen: `${tag}-${label}`,
          check: "scroll-end",
          what: `${e.where}: ${e.room}px after ${e.last}, takes ${e.need}`,
        });
    };
    const step = async (label: string, open: () => Promise<void>): Promise<void> => {
      try {
        await open();
        await screen(label);
      } catch (err) {
        await page.screenshot({ path: join(out, `${tag}-${label}-failed.png`) });
        found.push({ screen: `${tag}-${label}`, check: "walk", what: String(err).split("\n")[0] ?? "" });
      }
    };
    await page.goto(session.url);
    const list = page.getByRole("navigation", { name: "Tasks" });
    await list.waitFor();
    await step("coordinator", () => page.getByText("Question 6:").first().waitFor());
    await step("task", async () => {
      // Done, it is in the list's folded "done" group.
      await list.getByText(/^\d+ done$/).click();
      await list.locator("[data-row]").filter({ hasText: "Long 1" }).first().click();
      await page.getByTestId("transcript").waitFor();
    });
    for (const tab of await page.getByTestId("side-rail").getByRole("tab").all()) {
      const id = ((await tab.getAttribute("data-testid")) ?? "side-tab").replace("side-tab-", "");
      await step(`side-${id}`, () => tab.click());
    }
    await step("palette", () => page.keyboard.press("ControlOrMeta+KeyP"));
    await page.keyboard.press("Escape");
    await step("branch-menu", () => page.getByTestId("top-bar").getByTestId("top-branch").click());
    await page.keyboard.press("Escape");
    await step("settings", () => page.keyboard.press("ControlOrMeta+Comma"));
    const settings = page.getByTestId("settings");
    for (const group of await settings.getByRole("navigation").getByRole("button").all()) {
      const name = ((await group.textContent()) ?? "group").trim().toLowerCase().replace(/\W+/g, "-");
      await step(`settings-${name}`, () => group.click());
    }
    await context.close();
  }
  report(session, out, found);
}
