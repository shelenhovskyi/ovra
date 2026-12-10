import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { callCore, expect, loadProject, stopAgents, test } from "../test";

// Switching between conversations: a press on a list row shows the
// conversation at its end in a frame or two. A long one draws a screen of
// entries before its first frame and the rest after it; drawing them all
// first took 80-230 ms a switch (tests/e2e/ux/switch.ts measures it in
// detail, on a bigger set).

/** Over this, a switch to a conversation already opened once is slow: it measured 30-70 ms alone in a cloud container. */
const SWITCH_MS = 250;
/** At most this many entries before the first frame: about a screen (`SOON` in Transcript and the Coordinator page). */
const FIRST_FRAME = 15;

test.afterEach(({ page }) => stopAgents(page));

type Shown = { ms: number; drawn: number };

/**
 * Presses the list row that starts with `start` and times, in the page, until a frame shows `start`
 * in the centre's heading and its conversation at its end, and that frame is drawn; with how many
 * entries were drawn then.
 */
async function press(page: Page, start: string): Promise<Shown> {
  return page.evaluate(async (start) => {
    const row = [...document.querySelectorAll<HTMLElement>("nav[aria-label=Tasks] [data-row]")].find((r) =>
      (r.textContent ?? "").trim().startsWith(start),
    );
    const centre = document.querySelector<HTMLElement>("[data-testid=centre-place]");
    if (!row || !centre) throw new Error(`no row ${start}`);
    const drawn = (): number =>
      centre.querySelectorAll("[role=log] ol.entries > li, [role=log] ol.talk > li[data-entry]").length;
    const ready = (): boolean => {
      if (![...centre.querySelectorAll("h1, h2")].some((h) => (h.textContent ?? "").includes(start))) return false;
      // A task's log scrolls itself; the Coordinator's scrolls in the centre's body.
      const log = centre.querySelector<HTMLElement>("[role=log]");
      const box =
        log && /auto|scroll/.test(getComputedStyle(log).overflowY)
          ? log
          : log?.closest<HTMLElement>("[data-testid=centre-body]");
      return (
        !!box &&
        drawn() > 0 &&
        (box.style.flexDirection === "column-reverse"
          ? -box.scrollTop
          : box.scrollHeight - box.scrollTop - box.clientHeight) <= 2
      );
    };
    const t0 = performance.now();
    row.click();
    return new Promise<Shown>((done, fail) => {
      const check = (): void => {
        if (performance.now() - t0 > 5000) {
          fail(new Error(`${start} did not show`));
          return;
        }
        if (!ready()) {
          requestAnimationFrame(check);
          return;
        }
        const count = drawn();
        // A task posted from the frame's callbacks runs once that frame is drawn.
        const after = new MessageChannel();
        after.port1.onmessage = () => done({ ms: performance.now() - t0, drawn: count });
        after.port2.postMessage(0);
      };
      requestAnimationFrame(check);
    });
  }, start);
}

test("switching between long conversations draws a screen first, at once", async ({ page }) => {
  const url = process.env.OVRA_URL ?? "";
  const dir = mkdtempSync(join(tmpdir(), "ovra-switch-"));
  writeFileSync(join(dir, "README.md"), "readme\n");
  const git = (...args: string[]) => execFileSync("git", args, { cwd: dir });
  git("init", "-q", "-b", "main");
  git("-c", "user.name=e2e", "-c", "user.email=e2e@example.invalid", "commit", "-q", "--allow-empty", "-m", "start");
  await loadProject(page, dir);
  const project = await page.evaluate(() => localStorage.getItem("ovra.project"));
  // A task of sixty messages, and eighteen lines with the Coordinator: more than a screen of them.
  await callCore(url, [
    { method: "orchestration.start", params: { project, prompt: "Long 1: read it through", solo: true } },
  ]);
  for (let n = 1; n <= 9; n++)
    await callCore(url, [{ method: "coordinator.send", params: { project, text: `Line ${n}: is it done?` } }]);
  await expect
    .poll(
      async () => {
        const [sessions, thread] = (await callCore(url, [
          { method: "agents.list", params: { project } },
          { method: "coordinator.history", params: { project } },
        ])) as [{ status: { state: string } }[], { entries: unknown[] }];
        return sessions.some((s) => s.status.state !== "working") && thread.entries.length >= 18;
      },
      { timeout: 8000 },
    )
    .toBe(true);
  const list = page.getByRole("navigation", { name: "Tasks" });
  await expect(list.locator("[data-row]").filter({ hasText: "Long 1:" })).toHaveCount(1);
  const rows = ["Long 1:", "Coordinator"];
  // Once each, so each conversation has come from the core; then round and round.
  for (const row of rows) await press(page, row);
  const times: number[] = [];
  for (let round = 0; round < 3; round++)
    for (const row of rows) {
      const shown = await press(page, row);
      expect(shown.drawn, `${row}: entries drawn before its first frame`).toBeLessThanOrEqual(FIRST_FRAME);
      times.push(shown.ms);
    }
  times.sort((a, b) => a - b);
  expect(times[Math.floor(times.length / 2)], `median switch, of ${times.map(Math.round).join(", ")} ms`).toBeLessThan(
    SWITCH_MS,
  );
});
