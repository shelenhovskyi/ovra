import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, test } from "../test";

// The daemon runs with --fake-browser: every page shows one still frame (a dark
// bar on grey) and its one element, button "Save", is under every point. A task
// that starts with "Browse" runs in a fake sandbox behind its netproxy, so its
// session may open pages, and asks for no approvals.
test("the person opens a page, sees it, and picks an element for the next reply", async ({ page }) => {
  const url = process.env.OVRA_URL;
  if (!url) throw new Error("OVRA_URL is not set; globalSetup did not run");
  const dir = mkdtempSync(join(tmpdir(), "ovra-browser-"));
  writeFileSync(join(dir, "README.md"), "readme\n");
  await loadProject(page, dir, url);
  await expect(page.getByTestId("project-name")).toBeVisible();
  await page.getByRole("button", { name: "Options" }).click();
  await page.getByRole("menuitemcheckbox", { name: "Work in my folder, not in a copy" }).click();
  await page.keyboard.press("Escape");
  await page.getByRole("textbox", { name: "Tell the Coordinator what to do" }).fill("Browse the page");
  await page.keyboard.press("ControlOrMeta+Enter");
  await page
    .getByRole("navigation", { name: "Tasks" })
    .getByRole("button", { name: /^Browse the page/ })
    .click();
  await expect(page.getByTestId("transcript").getByText("I will look at the page.")).toBeVisible();

  await page.keyboard.press("ControlOrMeta+K");
  await page.getByRole("combobox", { name: "Search files, or type > for commands" }).fill(">agent browser");
  await expect(page.getByRole("option", { selected: true })).toContainText("Agent browser");
  await page.keyboard.press("Enter");
  const browser = page.getByTestId("browser");
  await browser.getByRole("textbox", { name: "Address" }).fill("localhost:5173");
  await browser.getByRole("button", { name: "Open in new tab" }).click();
  // No server runs there, so the person decides.
  const ask = browser.getByRole("group", { name: "Let the agent open http://localhost:5173?" });
  await ask.getByRole("button", { name: "Allow" }).click();
  await expect(ask).toBeHidden();

  const canvas = browser.getByTestId("browser-canvas");
  await expect(canvas).toBeVisible();
  // The frame is drawn: the canvas's middle shows the page, not nothing.
  await expect
    .poll(
      () =>
        canvas.evaluate((el: HTMLCanvasElement) => {
          const ctx = el.getContext("2d");
          return ctx ? ctx.getImageData(el.width / 2, el.height / 2, 1, 1).data[3] : 0;
        }),
      { intervals: [25] },
    )
    .toBe(255);

  await browser.getByTestId("browser-pick").click();
  const stage = browser.getByTestId("browser-stage");
  // In the frame's upper left, away from where notifications show.
  const box = await stage.boundingBox();
  const { width, height } = box ?? { width: 0, height: 0 };
  const [frameWidth, frameHeight] = [Math.min(width, height * 1.6), Math.min(height, width / 1.6)];
  const corner = { position: { x: width / 2 - frameWidth / 4, y: height / 2 - frameHeight / 4 } };
  await stage.hover(corner);
  await expect(browser.getByTestId("browser-hover-box")).toContainText('button "Save"');
  await stage.click(corner);
  // The pick waits under the page, to go with the next reply.
  await expect(browser.getByTestId("browser-pick-item")).toContainText('button "Save"');
});
