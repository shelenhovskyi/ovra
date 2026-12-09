import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, stopAgents, test } from "../test";

// Later (docs/specs/later.md): kept from the box instead of started, a fold
// under the project's tasks, and Start makes it a task.

// The daemon is shared: the started task must not ask during a later test.
test.afterEach(({ page }) => stopAgents(page));

test("keeps a task for later from the box and starts it from the Later fold", async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-later-"));
  writeFileSync(join(dir, "README.md"), "notes\n");
  await loadProject(page, dir);
  const centre = page.getByTestId("centre-place");
  const field = centre.getByRole("textbox", { name: "Tell the Coordinator what to do" });
  await field.fill("Write the release notes");
  await field.press("Alt+Enter");
  await expect(field).toHaveValue("");

  const fold = page.getByRole("button", { name: "Later · 1" });
  await fold.click();
  const later = page.getByTestId("later");
  await expect(later.locator(".title")).toHaveText(["Write the release notes"]);
  await later.getByRole("button", { name: "Start Write the release notes" }).click({ force: true });
  await expect(fold).toHaveCount(0);
  await expect(page.locator("[data-row] .title", { hasText: "Write the release notes" })).toBeVisible();
});
