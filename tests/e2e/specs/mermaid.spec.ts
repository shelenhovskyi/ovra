import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, test } from "../test";

// The real Mermaid, loaded on demand in the built UI with a frozen
// Object.prototype as in the desktop window: a ```mermaid block in a
// Markdown file is drawn as SVG text, one that does not parse keeps its source.
test("draws a mermaid block in a Markdown file and keeps the source of a broken one", async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-mermaid-"));
  writeFileSync(
    join(dir, "README.md"),
    "# Flow\n\n```mermaid\ngraph TD\n  Plan --> Build\n```\n\n```mermaid\ngraph ??? nope\n```\n",
  );
  await loadProject(page, dir, undefined, { side: { tab: "files", width: "full" } });
  const side = page.getByTestId("side-over");
  await side.getByRole("treeitem", { name: /README\.md/ }).dblclick();
  const view = side.getByTestId("markdown-view");
  const diagram = view.locator("pre.diagram .diagram-svg svg");
  await expect(diagram).toBeVisible();
  await expect(diagram).toContainText("Build");
  // Labels are SVG text, never HTML in a foreignObject.
  await expect(diagram.locator("foreignObject")).toHaveCount(0);
  await expect(view.locator(".diagram-note")).toHaveText("Could not draw this diagram; its source:");
  await expect(view.locator("pre:not(.diagram) code")).toContainText("graph ??? nope");
});
