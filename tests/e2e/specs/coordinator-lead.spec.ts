import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { clickWhenArmed, expect, loadProject, stopAgents, test } from "../test";

// The Coordinator leads the work (docs/specs/coordinator-lead.md). With
// --fake-agent a task that starts with "Triage" starts one part, which asks
// for review mid-turn and then writes its report; the task goes on once the
// part's turn ends, and the Coordinator reports how it settled.
test.afterEach(({ page }) => stopAgents(page));

async function project(page: import("@playwright/test").Page): Promise<void> {
  const dir = mkdtempSync(join(tmpdir(), "ovra-lead-"));
  writeFileSync(join(dir, "README.md"), "feedback\n");
  const git = (...args: string[]) => execFileSync("git", args, { cwd: dir });
  git("init", "-q", "-b", "main");
  git("config", "user.name", "e2e");
  git("config", "user.email", "e2e@example.invalid");
  git("add", ".");
  git("commit", "-q", "-m", "start");
  await loadProject(page, dir);
}

test("a task goes on when its part's report is in, and the Coordinator reports it", async ({ page }) => {
  await project(page);
  const coordinator = page.getByRole("main", { name: "Coordinator" });
  await page.getByRole("textbox", { name: "Tell the Coordinator what to do" }).fill("Triage the feedback");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(coordinator.getByTestId("coordinator-task").first()).toContainText("Triage the feedback");

  // Parent, part, report, parent again: the task went on by itself. Its report folds into the
  // Started line right above it (one task, one row), which says its word now.
  const line = coordinator.getByTestId("coordinator-task").first();
  // Three agent turns end before it: on a loaded machine that takes longer than one step.
  await expect(line).toContainText("Nothing to review", { timeout: 6_000 });
  await expect(coordinator.getByTestId("coordinator-report")).toHaveCount(0);
  await line.getByRole("button", { name: /Triage the feedback/ }).click();
  await expect(page.getByTestId("transcript").getByText("Its report is in: 33 items in 6 areas.")).toBeVisible();
  // The agent is named by the title its Coordinator gave it, not by its id.
  await expect(page.getByTestId("transcript")).toContainText("agent Sort the feedback");
});

// "Relay": the lead starts a quick part (writes a file once allowed, asks for review) and a slow
// one that works on until the lead heard the quick one; the lead's turn ends between them. The task is not done, so its dock keeps the field, and
// "Ready to look at" waits until the slow part is in too.
test("a task is not ready to look at while its lead waits for a part that still works", async ({ page }) => {
  await project(page);
  const coordinator = page.getByRole("main", { name: "Coordinator" });
  await page.getByRole("textbox", { name: "Tell the Coordinator what to do" }).fill("Relay the check");
  await page.keyboard.press("ControlOrMeta+Enter");
  const line = coordinator.getByTestId("coordinator-task").first();
  await expect(line).toContainText("Relay the check");
  // The parts' approval cards push the line up under the page's header, as a person
  // sees it: they scroll up to it. Playwright's own scroll (no wheel) reads to the
  // conversation as a reflow, so the end was pinned again (kit/follow-end.ts).
  await coordinator.getByRole("log").hover();
  await page.mouse.wheel(0, -4000);
  await line.getByRole("button", { name: /Relay the check/ }).click();
  const transcript = page.getByTestId("transcript");
  const dock = page.getByTestId("centre-dock");
  // Notes every time "Ready to look at" stands in the conversation before the slow part's turn ended.
  await page.evaluate(() => {
    const seen: string[] = [];
    (window as unknown as { barSeen: string[] }).barSeen = seen;
    const look = () => {
      const bar = document.querySelector("[data-testid=ready-card]") !== null;
      const slowDone = document.querySelector("[data-testid=transcript]")?.textContent?.includes("relay-slow ended");
      if (bar && !slowDone) seen.push(document.querySelector("[data-testid=transcript]")?.textContent ?? "");
    };
    new MutationObserver(look).observe(document.body, { subtree: true, childList: true, characterData: true });
  });
  await clickWhenArmed(page, dock.getByRole("button", { name: "Allow once" }));
  await expect(transcript.getByText("One part is in; I wait for the other.")).toBeVisible();
  await expect(dock.getByRole("textbox")).toBeVisible();
  await expect(transcript.getByText("Both parts are in.")).toBeVisible();
  await expect(page.getByTestId("ready-card")).toBeVisible();
  expect(await page.evaluate(() => (window as unknown as { barSeen: string[] }).barSeen)).toEqual([]);
});
