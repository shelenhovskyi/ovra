import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { coveredRows } from "../rows";
import { callCore, expect, loadProject, stopAgents, test } from "../test";

// The "N waiting" line over the box, while what waits is out of sight: it lay
// over the conversation's end and hid the steps the Coordinator offered there
// (owner's Mac, 2026-12-11). It has a room of its own now; the harness checks
// after every test that nothing placed around a conversation covers its lines
// (rows.ts `coveredRows`), and this test leaves the line showing, the
// conversation scrolled a little up from its end, where it used to cover them.
test.afterEach(({ page }) => stopAgents(page));

test("the waiting line over the box covers no line of the conversation", async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-wait-line-"));
  writeFileSync(join(dir, "README.md"), "app\n");
  const git = (...args: string[]) => execFileSync("git", args, { cwd: dir });
  git("init", "-q", "-b", "main");
  git("config", "user.name", "e2e");
  git("config", "user.email", "e2e@example.invalid");
  git("add", ".");
  git("commit", "-q", "-m", "start");
  await page.setViewportSize({ width: 1024, height: 640 });
  await loadProject(page, dir);
  const coordinator = page.getByRole("main", { name: "Coordinator" });
  await page.getByRole("textbox", { name: "Tell the Coordinator what to do" }).fill("Questions about TestFlight");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(coordinator.getByTestId("coordinator-question")).toHaveCount(2);

  // Long answers after it push what waits out of sight, up.
  const url = process.env.OVRA_URL ?? "";
  const [project] = (await callCore(url, [{ method: "projects.add", params: { root: dir } }])) as { id: string }[];
  const id = project?.id;
  if (!id) throw new Error("project not found");
  // The fake Coordinator answers a question with itself.
  const rows = Array.from({ length: 10 }, (_, i) => `| Item ${i} | Waits for a look | Open it |`).join("\n");
  for (const n of [1, 2])
    await callCore(url, [
      {
        method: "coordinator.send",
        params: {
          project: id,
          text: `Part ${n}: what is left?\n\n| What | State | Do |\n|---|---|---|\n${rows}\n\nRight?`,
        },
      },
    ]);
  await expect(coordinator.getByText("Part 2: what is left?").last()).toBeVisible();
  const line = page.getByTestId("coordinator-wait-line");
  await expect(line).toBeVisible();

  // Just short of the end: the last lines stand where the line over the box is.
  const body = coordinator.getByTestId("centre-body");
  await body.hover();
  await page.mouse.wheel(0, -80);
  await expect.poll(() => body.evaluate((el) => el.scrollHeight - el.scrollTop - el.clientHeight)).toBeGreaterThan(60);
  await expect(line).toBeVisible();
  expect(await page.evaluate(coveredRows)).toEqual([]);
});
