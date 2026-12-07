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
  await expect(line).toContainText("No changes", { timeout: 6_000 });
  await expect(coordinator.getByTestId("coordinator-report")).toHaveCount(0);
  await line.getByRole("button", { name: /Triage the feedback/ }).click();
  await expect(page.getByTestId("transcript").getByText("Its report is in: 33 items in 6 areas.")).toBeVisible();
  // The agent is named by the title its Coordinator gave it, not by its id.
  await expect(page.getByTestId("transcript")).toContainText("agent Sort the feedback");
});

// "Relay": the lead starts a quick part (writes a file once allowed, asks for review) and a slow
// one that works on for three seconds; the lead's turn ends between them. The task is not done, so its dock keeps the field, with no Ask for changes or
// Show changes, until the slow part is in too.
test("a task shows no decision bar while its lead waits for a part that still works", async ({ page }) => {
  await project(page);
  const coordinator = page.getByRole("main", { name: "Coordinator" });
  await page.getByRole("textbox", { name: "Tell the Coordinator what to do" }).fill("Relay the check");
  await page.keyboard.press("ControlOrMeta+Enter");
  const line = coordinator.getByTestId("coordinator-task").first();
  await expect(line).toContainText("Relay the check");
  await line.getByRole("button", { name: /Relay the check/ }).click();
  const transcript = page.getByTestId("transcript");
  const dock = page.getByTestId("centre-dock");
  // Notes every time a decision bar stands in the dock before the slow part's turn ended.
  await page.evaluate(() => {
    const seen: string[] = [];
    (window as unknown as { barSeen: string[] }).barSeen = seen;
    const look = () => {
      const bar = [...document.querySelectorAll("[data-testid=centre-dock] button")].some(
        (b) => b.textContent?.trim() === "Ask for changes",
      );
      const slowDone = document.querySelector("[data-testid=transcript]")?.textContent?.includes("relay-slow ended");
      if (bar && !slowDone) seen.push(document.querySelector("[data-testid=transcript]")?.textContent ?? "");
    };
    new MutationObserver(look).observe(document.body, { subtree: true, childList: true, characterData: true });
  });
  await clickWhenArmed(page, dock.getByRole("button", { name: "Allow once" }));
  await expect(transcript.getByText("One part is in; I wait for the other.")).toBeVisible();
  await expect(dock.getByRole("textbox")).toBeVisible();
  await expect(transcript.getByText("Both parts are in.")).toBeVisible({ timeout: 6_000 });
  await expect(dock.getByRole("button", { name: "Ask for changes" })).toBeVisible();
  expect(await page.evaluate(() => (window as unknown as { barSeen: string[] }).barSeen)).toEqual([]);
});
