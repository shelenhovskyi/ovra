import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, test } from "../test";

// docs/specs/terminal-sessions.md. The fake agent finds the conversations a
// test writes to `.fake-terminal-conversations.json`, and its "claude" in a
// terminal says the command the real one would run.
test("a conversation from the terminal continues here as a task, and a stopped task continues in the terminal", async ({
  page,
}) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-from-terminal-"));
  const now = Date.now();
  writeFileSync(
    join(dir, ".fake-terminal-conversations.json"),
    JSON.stringify([
      { id: "c-1", title: "Add a dark theme to the settings page", active_ms: now - 60_000 },
      { id: "c-2", title: "Tidy the README", active_ms: now - 3_600_000 },
    ]),
  );
  await loadProject(page, dir);

  await page.getByRole("navigation", { name: "Tasks" }).getByRole("button", { name: "Earlier tasks" }).click();
  const earlier = page.getByTestId("sheet");
  const group = earlier.getByRole("list", { name: "From the terminal" });
  await expect(group.getByRole("listitem")).toHaveCount(2);
  await group
    .getByRole("listitem")
    .filter({ hasText: "Add a dark theme" })
    .getByRole("button", { name: "Continue here" })
    .click();

  // A stopped task whose next message continues that conversation.
  const task = page.getByRole("main", { name: "Task" });
  await expect(task.getByTestId("transcript")).toContainText("Started in a terminal: its earlier messages show there.");
  await expect(page.getByRole("textbox", { name: /message/i }).first()).toBeVisible();

  await task.getByRole("button", { name: "More" }).click();
  await page.getByRole("menuitem", { name: "Continue in terminal" }).click();
  const panel = page.getByRole("region", { name: "Terminal panel" });
  await expect(panel.getByRole("tab", { name: /Claude: Add a dark theme/ })).toHaveAttribute("aria-selected", "true");
  await expect(panel.locator(".xterm-rows")).toContainText("$ claude --resume c-1");
});
