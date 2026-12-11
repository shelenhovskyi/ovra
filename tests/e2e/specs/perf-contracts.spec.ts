import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, type Page, test } from "../test";

// Performance contracts: each test counts work the window does (chunks
// loaded, requests made) instead of timing it, so it holds on any machine.
// A contract names the work in its title, starting "contract:".

/** The page's loaded resources whose file name matches `name`, cache hits included. */
function loaded(page: Page, name: RegExp): Promise<string[]> {
  return page.evaluate(
    (source) =>
      performance
        .getEntriesByType("resource")
        .map((entry) => entry.name.split("/").pop() ?? "")
        .filter((file) => new RegExp(source, "i").test(file)),
    name.source,
  );
}

test("contract: a Markdown file loads Mermaid only when it has a mermaid block", async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-contract-md-"));
  writeFileSync(
    join(dir, "notes.md"),
    "# Notes\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\n```rust\nfn main() {}\n```\n\n- [ ] a task\n",
  );
  writeFileSync(join(dir, "flow.md"), "# Flow\n\n```mermaid\ngraph TD\n  Plan --> Build\n```\n");
  await loadProject(page, dir, undefined, { side: { tab: "files", width: "full" } });
  const side = page.getByTestId("side-over");

  await side.getByRole("treeitem", { name: /notes\.md/ }).dblclick();
  await expect(side.getByTestId("markdown-view").locator("table")).toBeVisible();
  expect(await loaded(page, /mermaid/)).toEqual([]);

  // The same check sees Mermaid once a file needs it.
  await side.getByRole("treeitem", { name: /flow\.md/ }).dblclick();
  await expect(side.getByTestId("markdown-view").locator("pre.diagram svg")).toBeVisible();
  expect(await loaded(page, /mermaid/)).toContainEqual(expect.stringMatching(/^mermaid\.core-/));
});
