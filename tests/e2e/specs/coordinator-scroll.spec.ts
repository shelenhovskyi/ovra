import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expectScrollEnds, gapAboveDock, gapUnderHead } from "../scroll";
import { callCore, expect, loadProject, stopAgents, test } from "../test";

/** A long answer with a table: the fake Coordinator answers a question with itself. */
function question(project: string, n: number): string {
  const rows = Array.from(
    { length: 8 },
    (_, i) => `| Item ${i} | Waits for a look at the result of the part | Open it |`,
  );
  return `${project} ${n}: what is left?\n\n| What | State | What to do |\n|---|---|---|\n${rows.join("\n")}\n\nRight?`;
}

/** Fills `project`'s Coordinator conversation with six long answers. */
async function fill(url: string, project: string, name: string): Promise<void> {
  for (let n = 1; n <= 6; n++)
    await callCore(url, [{ method: "coordinator.send", params: { project, text: question(name, n) } }]);
  await expect
    .poll(async () => {
      const [thread] = (await callCore(url, [{ method: "coordinator.history", params: { project } }])) as {
        entries: unknown[];
      }[];
      return thread?.entries.length ?? 0;
    })
    .toBeGreaterThanOrEqual(12);
}

/** How far from its end the conversation shows, on the frame `marker` appears and the ten after it. */
async function fromEnd(page: Page, marker: string): Promise<number[]> {
  return page.evaluate(async (marker) => {
    const frame = (): Promise<void> => new Promise((r) => requestAnimationFrame(() => r()));
    const body = (): HTMLElement | null => document.querySelector("[data-testid=centre-body]");
    while (!body()?.textContent?.includes(marker)) await frame();
    const out: number[] = [];
    for (let i = 0; i < 11; i++) {
      const b = body();
      if (b)
        out.push(
          Math.round(
            b.style.flexDirection === "column-reverse" ? -b.scrollTop : b.scrollHeight - b.scrollTop - b.clientHeight,
          ),
        );
      await frame();
    }
    return out;
  }, marker);
}

// The owner switched to another project's Coordinator and its conversation jumped and stopped short
// of its end: the scroll and the "already drawn" count were the other project's.
test("another project's Coordinator opens at its own end, and stays there", { tag: "@extra" }, async ({ page }) => {
  const url = process.env.OVRA_URL ?? "";
  const dirs = ["alpha", "bravo"].map((name) => {
    const dir = mkdtempSync(join(tmpdir(), `ovra-scroll-${name}-`));
    writeFileSync(join(dir, "README.md"), `${name}\n`);
    return dir;
  });
  const [alpha, bravo] = (await callCore(
    url,
    dirs.map((root) => ({ method: "projects.add", params: { root } })),
  )) as { id: string }[];
  if (!alpha || !bravo) throw new Error("projects not added");
  await fill(url, alpha.id, "Alpha");
  await fill(url, bravo.id, "Bravo");
  await page.addInitScript((ids) => localStorage.setItem("ovra.projects", JSON.stringify(ids)), [alpha.id, bravo.id]);
  await page.setViewportSize({ width: 1280, height: 720 });
  await loadProject(page, dirs[0] as string);
  expect(Math.max(...(await fromEnd(page, "Alpha 6:")))).toBeLessThanOrEqual(2);
  // The conversation scrolls right up to the box, never cut off at a band of blank over it (owner, 2026-12-07).
  for (const [width, height] of [
    [1280, 720],
    [1024, 520],
    [800, 600],
    [1600, 1000],
  ] as const) {
    await page.setViewportSize({ width, height });
    expect(await gapAboveDock(page), `blank above the box, ${width}x${height}`).toBeLessThanOrEqual(2);
    // ...and down to the header's line, never cut off at a strip of blank under it (owner, 2026-12-09).
    expect(await gapUnderHead(page), `blank under the header, ${width}x${height}`).toBe(0);
    // Yet scrolled to its end, it shows a clear gap after its last line (owner, 2026-12-08).
    await expectScrollEnds(page, `the Coordinator, ${width}x${height}`);
  }
  await page.setViewportSize({ width: 1280, height: 720 });

  const list = page.getByRole("navigation", { name: "Tasks" });
  // Read up in Alpha, then over to Bravo and back: each opens at its own end, never at the other's place.
  await page.getByTestId("centre-body").evaluate((b) => {
    b.scrollTop = -b.scrollHeight;
  });
  await list.locator(`[data-row="coordinator:${bravo.id}"]`).click();
  expect(Math.max(...(await fromEnd(page, "Bravo 6:")))).toBeLessThanOrEqual(2);
  await list.locator(`[data-row="coordinator:${alpha.id}"]`).click();
  expect(Math.max(...(await fromEnd(page, "Alpha 6:")))).toBeLessThanOrEqual(2);
});

test("a conversation opens drawn whole: lines that read its tasks do not come under it after its first frame", async ({
  page,
}) => {
  // The owner's Mac build (2026-12-11): on opening, the Coordinator's answer jumped up as the line of the task it
  // names came under it once the task list arrived, after the conversation was drawn.
  const dir = mkdtempSync(join(tmpdir(), "ovra-scroll-whole-"));
  writeFileSync(join(dir, "README.md"), "app\n");
  await loadProject(page, dir);
  const box = page.getByRole("textbox", { name: "Tell the Coordinator what to do" });
  const conversation = page.getByRole("log", { name: "Conversation with the Coordinator" });
  await box.fill("Research the third process version");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(conversation.getByTestId("coordinator-task").first()).toBeVisible();
  await box.fill("[Opening a branch: “Research the third process version” looks into a rewrite.]");
  await page.keyboard.press("ControlOrMeta+Enter");
  const named = conversation.getByTestId("coordinator-named");
  await expect(named).toBeVisible();
  // The task list comes only after the conversation's history, two frames later.
  // Once let go, the route passes everything at once: it stays on the page for the worker's next tests.
  const held: (() => void)[] = [];
  let history = false;
  let hold = true;
  await page.routeWebSocket(/\/ws/, (ws) => {
    const server = ws.connectToServer();
    const lists = new Set<number>();
    const read = (message: string | Buffer): { id?: number; method?: string; result?: { data?: unknown } } => {
      try {
        return JSON.parse(String(message));
      } catch {
        return {};
      }
    };
    ws.onMessage((message) => {
      const frame = read(message);
      if (frame.method === "agents.list" && frame.id !== undefined) lists.add(frame.id);
      server.send(message);
    });
    server.onMessage((message) => {
      const frame = read(message);
      const data = frame.result?.data as { entries?: unknown } | undefined;
      if (data?.entries !== undefined) history = true;
      if (hold && frame.id !== undefined && lists.has(frame.id)) held.push(() => ws.send(message));
      else ws.send(message);
    });
  });
  // Where the answer stands on each frame from its first one.
  await page.addInitScript(() => {
    const tops: number[] = [];
    (window as unknown as { e2eTops: number[] }).e2eTops = tops;
    const frame = () => {
      const said = [...document.querySelectorAll("[data-testid=coordinator-reply]")].at(-1);
      if (said) tops.push(Math.round(said.getBoundingClientRect().top));
      requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  });
  await page.reload();
  await expect.poll(() => history && held.length > 0).toBe(true);
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  hold = false;
  for (const send of held.splice(0)) send();
  await expect(named).toBeVisible();
  await expect(conversation.getByTestId("coordinator-reply")).toBeVisible();
  const tops = await page.evaluate(() => (window as unknown as { e2eTops: number[] }).e2eTops);
  expect(new Set(tops).size, `the answer's top on each frame: ${tops.join(", ")}`).toBe(1);
  // Its task asks the person: stopped, it leaves the next tests' "Needs you" (one daemon per worker).
  await stopAgents(page);
});
