import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { root } from "../daemon";
import { callCore, expect, loadProject, test } from "../test";

const EXAMPLE = join(root, "examples/extensions/csv-table");

// Level 4 in headless mode (docs/specs/extensions.md): a browser cannot give
// a screen its own process, so the example's .csv opens as text, with no
// switch, and its page says where screens work.
test("in a browser a .csv opens as text and the CSV table's page says screens work in the app", async ({ page }) => {
  const url = process.env.OVRA_URL;
  if (!url) throw new Error("OVRA_URL is not set; globalSetup did not run");
  const [seen] = (await callCore(url, [{ method: "ext.inspect", params: { folder: EXAMPLE } }])) as { hash: string }[];
  await callCore(url, [{ method: "ext.add", params: { folder: EXAMPLE, hash: seen?.hash } }]);
  try {
    const dir = mkdtempSync(join(tmpdir(), "ovra-ext-"));
    writeFileSync(join(dir, "data.csv"), "name,size\nOvra,1\n");
    await loadProject(page, dir, url, { side: { tab: "files", width: "full" } });
    const side = page.getByTestId("side-over");
    await side.getByRole("treeitem", { name: /data\.csv/ }).dblclick();
    await expect(side.getByTestId("text-view")).toContainText("name,size");
    await expect(side.getByRole("radiogroup", { name: "Show as" })).toHaveCount(0);

    await page.keyboard.press("ControlOrMeta+Comma");
    const settings = page.getByRole("dialog", { name: "Settings" });
    await settings.getByRole("navigation", { name: "Settings panes" }).getByRole("button", { name: "Extras" }).click();
    await settings.getByTestId("open-extensions").click();
    await settings.locator("[data-ext='example.csv-table'] .open").click();
    await expect(settings.getByTestId("ext-screens-off")).toHaveText("Screens work in the Ovra app.");
  } finally {
    await callCore(url, [{ method: "ext.remove", params: { id: "example.csv-table" } }]);
  }
});
