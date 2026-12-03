import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, test } from "../test";

test("see a project's skills and instructions and open one", async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-catalog-"));
  mkdirSync(join(dir, ".claude", "skills", "release"), { recursive: true });
  writeFileSync(join(dir, "AGENTS.md"), "# Rules\n\nWrite English.\n");
  writeFileSync(
    join(dir, ".claude", "skills", "release", "SKILL.md"),
    "---\nname: release\ndescription: Cuts a release.\n---\n# Release steps\n",
  );
  writeFileSync(join(dir, ".claude", "skills", "release", "tag.sh"), "git tag\n");
  await loadProject(page, dir);

  await page.keyboard.press("ControlOrMeta+K");
  await page.getByRole("combobox", { name: "Search files, or type > for commands" }).fill(">skills");
  await expect(page.getByRole("option", { selected: true })).toContainText("Skills and tools");
  await page.keyboard.press("Enter");

  const view = page.getByTestId("catalog");
  await expect(view.getByRole("heading", { name: /^Instructions/ })).toBeVisible();
  await view.getByRole("button", { name: "release" }).click();
  const detail = view.getByTestId("catalog-detail");
  await expect(detail).toContainText("Cuts a release.");
  await expect(detail).toContainText(".claude/skills/release/tag.sh");
  await expect(view.getByTestId("catalog-text")).toContainText("Release steps");
  // Open shows the file in the side beside it, as wide as the side was.
  await view.getByTestId("catalog-open").click();
  await expect(page.getByTestId("side").getByRole("tab", { name: /SKILL\.md/ })).toBeVisible();
  await expect(view).toHaveCount(0);
});

test("make a command, edit it in place, and see a folder's own instructions", async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-catalog-"));
  mkdirSync(join(dir, "ui"), { recursive: true });
  writeFileSync(join(dir, "AGENTS.md"), "# Rules\n");
  writeFileSync(join(dir, "ui", "AGENTS.md"), "# UI\n\nSvelte only.\n");
  await loadProject(page, dir);
  await page.keyboard.press("ControlOrMeta+K");
  await page.getByRole("combobox", { name: "Search files, or type > for commands" }).fill(">skills");
  await page.keyboard.press("Enter");

  const view = page.getByTestId("catalog");
  await expect(view.getByRole("button", { name: "ui/AGENTS.md" })).toBeVisible();
  await view.getByTestId("catalog-new-open").click();
  await page.getByRole("menuitem", { name: "Command" }).click();
  await view.getByLabel("Name").fill("ship");
  await view.getByLabel("What it does").fill("Commit and push the work.");
  await view.getByTestId("new-create").click();

  const text = view.getByTestId("catalog-edit-text");
  await expect(text).toHaveValue(/Commit and push the work\./);
  await text.fill("---\ndescription: Commit and push.\n---\n\nCommit, then push.\n");
  await view.getByTestId("catalog-edit-save").click();
  await expect(view.getByTestId("catalog-text")).toContainText("Commit, then push.");
  await expect(view.getByTestId("catalog-detail")).toContainText("/ship");
  expect(readFileSync(join(dir, ".claude", "commands", "ship.md"), "utf8")).toContain("Commit, then push.");
});
