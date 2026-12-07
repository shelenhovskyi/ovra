import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, test } from "../test";

// The person's `!` commands (docs/specs/person-commands.md) in the
// Coordinator's box: the box turns into a command line, the command runs in
// the project's folder, and its output waits in the conversation for the next
// message. The fake pods print `fake <program>` for each step.
test("! in the Coordinator's box runs a command in the project's folder and its output goes with the next message", async ({
  page,
}) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-commands-"));
  writeFileSync(join(dir, "README.md"), "notes\n");
  await loadProject(page, dir);
  const centre = page.getByTestId("centre-place");
  const field = centre.locator("#coordinator-dock");
  await field.fill("! ls");
  // Command mode shows before Enter: its own chip and Run instead of Start.
  await expect(centre.getByTestId("command-chip")).toBeVisible();
  await expect(centre.getByRole("button", { name: "Run" })).toBeEnabled();
  await expect(centre.getByRole("button", { name: "Start" })).toHaveCount(0);
  await field.press("Enter");
  const run = centre.getByTestId("command-run");
  await expect(run.getByTestId("command-state")).toContainText("Done");
  await expect(run.locator("pre")).toHaveText("fake /bin/sh");
  await expect(run).toContainText("Goes to the Coordinator with your next message");
  await expect(field).toHaveValue("");

  await field.fill("What is here?");
  await field.press("Enter");
  await expect(run).toContainText("Went to the Coordinator with your message");

  // The same command goes on in the side's Terminal, typed and run there.
  await run.getByRole("button", { name: "Run again in Terminal" }).click();
  const terminal = page.getByRole("tabpanel", { name: "Terminal 1" });
  await expect(page.getByRole("tab", { name: "Terminal 2" })).toHaveCount(0);
  await expect(terminal.locator(".xterm-rows")).toContainText("ls");
});
