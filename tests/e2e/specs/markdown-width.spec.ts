import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, test } from "../test";

// A Markdown file in the side's Files keeps to its pane: a long code span, a
// long link, a wide table and a long line of a plain block wrap. Nothing
// pushes the preview wider than the pane, and nothing scrolls sideways.
test("a Markdown preview in the side keeps to its pane's width", { tag: "@look" }, async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-md-width-"));
  const long = "testTheSystemDialogReadsNorwegianOnANorwegianDevice".repeat(2);
  writeFileSync(
    join(dir, "NOTES.md"),
    [
      "# Notes",
      "",
      `Run \`${long}\` and see https://example.com/${long}/${long}.`,
      "",
      `| Name | Value |\n| --- | --- |\n| \`${long}\` | ${long} |`,
      "",
      "```",
      `echo ${long} ${long} ${long}`,
      "```",
      "",
    ].join("\n"),
  );
  await page.setViewportSize({ width: 1280, height: 820 });
  await loadProject(page, dir, undefined, { side: { tab: "files", width: "side" } });
  const side = page.getByTestId("side");
  await side.getByRole("treeitem", { name: /NOTES\.md/ }).dblclick();
  const view = side.getByTestId("markdown-view");
  await expect(view.locator("pre code")).toBeVisible();
  const at = await view.evaluate((el) => {
    const scroller = el.parentElement as HTMLElement;
    const pre = el.querySelector("pre") as HTMLElement;
    const box = el.getBoundingClientRect();
    const out = [...el.querySelectorAll("p, code:not(pre code), table")].filter(
      (child) => child.getBoundingClientRect().right > box.right + 1,
    ).length;
    return {
      pane: scroller.clientWidth,
      wide: scroller.scrollWidth,
      out,
      preScrolls: pre.scrollWidth > pre.clientWidth + 1,
    };
  });
  expect(at.wide).toBeLessThanOrEqual(at.pane);
  expect(at.out).toBe(0);
  expect(at.preScrolls).toBe(false);
});
