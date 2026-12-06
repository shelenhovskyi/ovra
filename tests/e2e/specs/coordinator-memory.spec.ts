import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, test } from "../test";

// What the Coordinator remembers (ADR 0034): a note it keeps shows in the
// conversation with Forget, and on its page from More, where Forget has Undo.
test("a note the Coordinator keeps shows in the conversation and on What it remembers", async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-memory-"));
  writeFileSync(join(dir, "README.md"), "notes\n");
  await loadProject(page, dir);
  const centre = page.getByTestId("centre-place");
  const field = centre.getByRole("textbox", { name: "Tell the Coordinator what to do" });
  await field.fill("Remember pick designs from variants");
  await field.press("Enter");
  const line = centre.getByTestId("coordinator-remembered");
  await expect(line).toContainText("Remembered: “pick designs from variants”");

  await centre.getByTestId("coordinator-more").click();
  await page.getByRole("menuitem", { name: "What it remembers" }).click();
  const memory = centre.getByTestId("memory-page");
  await expect(memory.getByTestId("memory-note")).toContainText("pick designs from variants");
  await memory.getByTestId("memory-forget").click();
  await expect(memory.getByTestId("memory-note")).toHaveCount(0);
  await memory.getByTestId("memory-undo").click();
  await expect(memory.getByTestId("memory-note")).toHaveCount(1);
  await page.keyboard.press("Escape");
  await expect(line.getByRole("button", { name: "Forget" })).toBeVisible();
});
