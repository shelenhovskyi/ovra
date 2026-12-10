import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, test } from "../test";

// Dictation (docs/specs/on-device.md): the fake computer hears "Fix the
// export button"; the words land where the caret was, and a second press
// stops listening.
test("dictated words land in the message box where the caret was", async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-dictation-"));
  writeFileSync(join(dir, "README.md"), "notes\n");
  await loadProject(page, dir);
  const centre = page.getByTestId("centre-place");
  const field = centre.getByRole("textbox", {
    name: "Tell the Coordinator what to do",
  });
  await field.fill("Please");
  const mic = centre.getByRole("button", { name: "Dictate" });
  await mic.click();
  await expect(field).toHaveValue("Please Fix the export button");
  const stop = centre.getByRole("button", { name: "Stop dictating" });
  await expect(stop).toHaveAttribute("aria-pressed", "true");
  await stop.click();
  await expect(centre.getByRole("button", { name: "Dictate" })).toBeVisible();
  await expect(field).toBeFocused();
});
