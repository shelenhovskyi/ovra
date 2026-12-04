import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, stopAgents, test } from "../test";

// The Coordinator leads the work (docs/specs/coordinator-lead.md). With
// --fake-agent a task that starts with "Triage" starts one part, which asks
// for review mid-turn and then writes its report; the task goes on once the
// part's turn ends, and the Coordinator reports how it settled.
test.afterEach(({ page }) => stopAgents(page));

test("a task goes on when its part's report is in, and the Coordinator reports it", async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-lead-"));
  writeFileSync(join(dir, "README.md"), "feedback\n");
  const git = (...args: string[]) => execFileSync("git", args, { cwd: dir });
  git("init", "-q", "-b", "main");
  git("config", "user.name", "e2e");
  git("config", "user.email", "e2e@example.invalid");
  git("add", ".");
  git("commit", "-q", "-m", "start");
  await loadProject(page, dir);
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
  // The part is named by the title its Coordinator gave it, not by its id.
  await expect(page.getByTestId("transcript")).toContainText("part Sort the feedback");
});
