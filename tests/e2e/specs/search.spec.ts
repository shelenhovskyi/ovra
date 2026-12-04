import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, test } from "../test";

function daemonUrl(): string {
  const raw = process.env.OVRA_URL;
  if (!raw) throw new Error("OVRA_URL is not set; globalSetup did not run");
  return raw;
}

// One project and one page for both: the search, then a replace.
test("Mod+Shift+F searches the project's files and opens a result at its match; Mod+Shift+H replaces in files", async ({
  page,
}) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-search-"));
  mkdirSync(join(dir, "src"));
  mkdirSync(join(dir, "ignored"));
  writeFileSync(join(dir, ".gitignore"), "ignored/\n");
  writeFileSync(join(dir, "src/main.rs"), "fn main() {\n    let needle = 1;\n}\n");
  writeFileSync(join(dir, "README.md"), "Nothing to see.\n");
  writeFileSync(join(dir, "ignored/skip.txt"), "needle\n");
  writeFileSync(join(dir, "open.txt"), "old\n");
  writeFileSync(join(dir, "closed.txt"), "an old (old)\n");

  await page.clock.install();
  await loadProject(page, dir, daemonUrl(), { side: { tab: "files", width: "full" } });
  await expect(page.getByRole("treeitem", { name: /README\.md/ })).toBeVisible();

  await page.keyboard.press("ControlOrMeta+Shift+F");
  const search = page.getByTestId("search");
  const query = search.getByRole("searchbox", { name: "Search text" });
  await expect(query).toBeFocused();
  // Text fields take the thin focus ring on their own edge, not the 2 px one.
  await expect(query).toHaveCSS("outline-width", "1px");
  await expect(query).toHaveCSS("outline-offset", "-1px");
  await page.keyboard.insertText("NEEDLE");
  // The search starts once typing pauses for a quarter of a second.
  await page.clock.fastForward(250);
  await expect(page.getByTestId("search-summary")).toHaveText("1 matching line in 1 file.");

  await search.getByRole("button", { name: /src\/main\.rs line 2/ }).click();
  await expect(page.getByRole("tab", { name: "main.rs" })).toHaveAttribute("aria-selected", "true");
  const text = page.getByTestId("side-over").locator(".cm-content");
  await expect(text).toBeFocused();
  await expect.poll(() => page.evaluate(() => document.getSelection()?.toString()), { intervals: [25] }).toBe("needle");

  // The tree is one click away and kept its state.
  await page.getByRole("tablist", { name: "Code panes" }).getByRole("tab", { name: "Files" }).click();
  await expect(page.getByRole("treeitem", { name: /README\.md/ })).toBeVisible();
  await expect(search).toBeHidden();

  // Replace: open files stay unsaved, others are written.
  await page.keyboard.press("ControlOrMeta+Shift+F");
  await expect(query).toBeFocused();
  await query.fill("old");
  await page.clock.fastForward(250);
  // Results show while the search runs; Replace all waits for it to finish.
  await expect(page.getByTestId("search-summary")).toHaveText("2 matching lines in 2 files.");
  await search.getByRole("button", { name: /open\.txt line 1/ }).click();
  await expect(page.getByRole("tab", { name: "open.txt" })).toHaveAttribute("aria-selected", "true");

  await page.keyboard.press("ControlOrMeta+Shift+H");
  await expect(search.getByRole("textbox", { name: "Replace with" })).toBeFocused();
  await page.keyboard.insertText("new");
  await page.keyboard.press("Enter");
  await expect(search.getByRole("alertdialog")).toContainText("Replace 3 matches in 2 files?");
  await page.keyboard.press("Enter");
  await expect(page.getByTestId("replace-note")).toHaveText(
    "Replaced 3 matches in 2 files. 1 open file has unsaved changes.",
  );

  await expect.poll(() => readFileSync(join(dir, "closed.txt"), "utf8"), { intervals: [25] }).toBe("an new (new)\n");
  expect(readFileSync(join(dir, "open.txt"), "utf8")).toBe("old\n");
  await expect(text).toHaveText("new");
  await expect(page.getByRole("tab", { name: "open.txt, unsaved changes" })).toBeVisible();
  // The search again finds nothing; the note above says why, so no "No results" state.
  await expect(page.getByTestId("search-summary")).toHaveText("");
  await expect(search.getByText("Check the spelling")).toHaveCount(0);
});
