import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, test } from "../test";

// A plan the Coordinator keeps (ADR 0034): its lines in the conversation,
// the file in the project, the Plan word in the header and the line on the Plan page.
test("the Coordinator's plan shows as lines, a file, a Plan word and a metro line", async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-plan-"));
  writeFileSync(join(dir, "README.md"), "notes\n");
  await loadProject(page, dir);
  const centre = page.getByTestId("centre-place");
  const field = centre.getByRole("textbox", { name: "Tell the Coordinator what to do" });
  // The fake Coordinator answers a bracketed word with that word: one label each.
  // Each answer adds one planned line; the next message waits for it, as the
  // line before it is already visible.
  const planned = centre.getByTestId("coordinator-planned");
  const labels = ["PLAN goal: Ship the beta", "PLAN stop: Sign in", "PLAN stop: Billing", "PLAN done: Sign in"];
  for (const [i, label] of labels.entries()) {
    await field.fill(`[${label}] go`);
    await field.press("Enter");
    await expect(planned).toHaveCount(i + 1);
  }
  await expect(planned.last()).toContainText("Done: “Sign in”");
  await expect
    .poll(() => readFileSync(join(dir, ".ovra/plan.md"), "utf8"), { intervals: [25] })
    .toContain("## Billing (now)");

  // The quiet Plan word in the Coordinator's header; the stop it is at in its tooltip.
  const ring = centre.getByTestId("plan-open");
  await expect(ring).toHaveAttribute("title", "Plan, now: Billing");
  await ring.click();
  const view = centre.getByTestId("plan-view");
  await expect(view).toContainText("Ship the beta");
  await expect(view.getByTestId("plan-stop").nth(1)).toHaveAttribute("aria-current", "step");
  await page.keyboard.press("Escape");
  await expect(field).toBeVisible();
});
