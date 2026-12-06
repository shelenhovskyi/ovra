import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, test } from "../test";

// A plan the Coordinator keeps (ADR 0034): its lines in the conversation,
// the file in the project, the ring on the row and the line on the Plan page.
test("the Coordinator's plan shows as lines, a file, a ring and a metro line", async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-plan-"));
  writeFileSync(join(dir, "README.md"), "notes\n");
  await loadProject(page, dir);
  const centre = page.getByTestId("centre-place");
  const field = centre.getByRole("textbox", { name: "Tell the Coordinator what to do" });
  // The fake Coordinator answers a bracketed word with that word: one label each.
  for (const label of ["PLAN goal: Ship the beta", "PLAN stop: Sign in", "PLAN stop: Billing", "PLAN done: Sign in"]) {
    await field.fill(`[${label}] go`);
    await field.press("Enter");
    await expect(centre.getByTestId("coordinator-planned").last()).toBeVisible();
  }
  await expect(centre.getByTestId("coordinator-planned").last()).toContainText("Done: “Sign in”");
  expect(readFileSync(join(dir, ".ovra/plan.md"), "utf8")).toContain("## Billing (now)");

  const ring = page.getByTestId("plan-ring");
  await expect(ring).toHaveText("1/2");
  await ring.click();
  const view = centre.getByTestId("plan-view");
  await expect(view).toContainText("Ship the beta");
  await expect(view.getByTestId("plan-stop").nth(1)).toHaveAttribute("aria-current", "step");
  await page.keyboard.press("Escape");
  await expect(field).toBeVisible();
});
