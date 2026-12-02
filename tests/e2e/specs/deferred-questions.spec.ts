import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, stopAgents, test } from "../test";

// Questions that wait (docs/specs/deferred-questions.md). With --fake-agent a
// task that starts with "Questions" asks the person two questions on the board
// and keeps working; the Coordinator page lists them one row each, and Send
// answers both.
test.afterEach(({ page }) => stopAgents(page));

test("an agent's questions wait on the Coordinator page, one row each, and Send answers them", async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-questions-"));
  writeFileSync(join(dir, "README.md"), "app\n");
  const git = (...args: string[]) => execFileSync("git", args, { cwd: dir });
  git("init", "-q", "-b", "main");
  git("config", "user.name", "e2e");
  git("config", "user.email", "e2e@example.invalid");
  git("add", ".");
  git("commit", "-q", "-m", "start");
  await loadProject(page, dir);
  const coordinator = page.getByRole("main", { name: "Coordinator" });
  await page.getByRole("textbox", { name: "Tell the Coordinator what to do" }).fill("Questions about TestFlight");
  await page.keyboard.press("ControlOrMeta+Enter");

  const questions = coordinator.getByTestId("coordinator-questions");
  const rows = questions.locator("button[data-row]");
  await expect(rows).toHaveCount(2);
  await expect(rows.first()).toContainText("Switch to SF Symbols");
  await rows.first().click();
  await expect(questions.getByRole("radio", { name: /Redraw at @3x/ })).toContainText("needs the designer's files");
  await questions.getByRole("radio", { name: /Redraw at @3x/ }).click();
  await expect(rows.first()).toContainText("Redraw at @3x");
  await questions.getByRole("button", { name: "Send 2 answers" }).click();
  await expect(questions).toHaveCount(0);
});
