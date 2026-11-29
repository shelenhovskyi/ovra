import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, loadProject, test } from "../test";

/** Opens a new folder with `count` files and waits for the tree. */
async function openProject(page: Page, prefix: string, count = 1): Promise<void> {
  const url = process.env.OVRA_URL;
  if (!url) throw new Error("OVRA_URL is not set; globalSetup did not run");
  const dir = mkdtempSync(join(tmpdir(), prefix));
  for (let i = 0; i < count; i++) writeFileSync(join(dir, `file-${String(i).padStart(3, "0")}.txt`), `${i}\n`);
  await loadProject(page, dir, url);
  await expect(page.getByRole("treeitem", { name: /file-000\.txt/ })).toBeVisible();
}

test("side panels resize, fold and swap, and the layout survives a reload", async ({ page }) => {
  await openProject(page, "ovra-layout-");
  const sidebar = page.getByTestId("sidebar");
  const handle = page.getByRole("separator", { name: "Resize Files" });
  await expect(handle).toHaveAttribute("aria-valuenow", "260");

  // Keyboard: arrows step, Home and End go to the limits (End leaves the main
  // area 320 px beside Agents in a 1280 px window); a double click resets.
  await handle.focus();
  await page.keyboard.press("ArrowRight");
  await expect(handle).toHaveAttribute("aria-valuenow", "276");
  await page.keyboard.press("End");
  await expect(handle).toHaveAttribute("aria-valuenow", String(1280 - 52 - 16 - 320 - 320));
  await page.keyboard.press("Home");
  await expect(handle).toHaveAttribute("aria-valuenow", "160");
  await handle.dblclick();
  await expect(handle).toHaveAttribute("aria-valuenow", "260");

  // Dragging away from the edge widens it.
  const box = await handle.boundingBox();
  if (!box) throw new Error("no handle box");
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + 60, box.y + box.height / 2);
  await page.mouse.up();
  await expect(handle).toHaveAttribute("aria-valuenow", "316");
  expect(Math.round((await sidebar.boundingBox())?.width ?? 0)).toBe(316);

  // Swap sides from the palette: the rail goes with Files. Then fold Files
  // with the title bar's toggle: no strip, the rail unfolds it. Agents hides
  // on Alt+Mod+0 and comes back the same way; hidden, New task (Alt+N in a
  // browser tab, Mod+N in the app) goes to Tasks.
  const agents = page.getByTestId("agents");
  const rail = page.getByRole("navigation", { name: "Views" });
  const files = rail.getByRole("button", { name: "Files", exact: true });
  await page.keyboard.press("ControlOrMeta+Shift+P");
  await page.getByRole("combobox", { name: "Type a command" }).fill("Swap side panels");
  await page.keyboard.press("Enter");
  expect((await agents.boundingBox())?.x ?? 0).toBeLessThan((await sidebar.boundingBox())?.x ?? 0);
  expect((await rail.boundingBox())?.x ?? 0).toBeGreaterThan((await sidebar.boundingBox())?.x ?? 0);
  const title = page.locator("header.title");
  await title.getByRole("button", { name: "Sidebar", pressed: true }).click();
  await expect(files).toHaveAttribute("aria-pressed", "false");
  expect(Math.round((await sidebar.boundingBox())?.width ?? 0)).toBe(0);
  // Code has no Agents button: the column is the command's.
  await expect(title.getByRole("button", { name: "Agents", exact: true })).toHaveCount(0);
  await page.keyboard.press("Alt+ControlOrMeta+0");
  await expect(agents).toBeHidden();
  await page.keyboard.press("Alt+ControlOrMeta+0");
  await expect(agents).toBeVisible();
  await page.keyboard.press("Alt+ControlOrMeta+0");
  await expect(agents).toBeHidden();
  await page.keyboard.press("Alt+N");
  await expect(title).toHaveAttribute("data-view", "tasks");
  await expect(page.getByRole("textbox", { name: "Describe a task" })).toBeFocused();
  await title.getByRole("button", { name: "Code", exact: true }).click();
  await expect(agents).toBeHidden();
  await page.keyboard.press("Alt+ControlOrMeta+0");
  await expect(agents).toBeVisible();
  // The rail's bottom: Terminal and Settings, which opens as a window over the app and closes on a second press.
  const gear = rail.getByRole("button", { name: "Settings" });
  await gear.click();
  const settings = page.getByRole("dialog", { name: "Settings" });
  await expect(settings.getByRole("searchbox", { name: "Search settings" })).toBeFocused();
  await expect(gear).toHaveAttribute("aria-pressed", "true");
  // Escape closes it, and the gear has the focus again.
  await page.keyboard.press("Escape");
  await expect(settings).toBeHidden();
  await expect(gear).toBeFocused();

  await page.reload();
  await expect(files).toHaveAttribute("aria-pressed", "false");
  expect((await agents.boundingBox())?.x ?? 0).toBeLessThan((await rail.boundingBox())?.x ?? 0);
  // The rail's Files button unfolds it, at the width it had.
  await files.click();
  await expect(page.getByRole("separator", { name: "Resize Files" })).toHaveAttribute("aria-valuenow", "316");
});

test("the window never scrolls, whatever a panel scrolls into view, and icon buttons centre their icons", async ({
  page,
}) => {
  await page.setViewportSize({ width: 1280, height: 600 });
  await openProject(page, "ovra-noscroll-", 80);
  // The tree only renders rows near its viewport: End scrolls the last one in.
  await page.getByRole("treeitem", { name: /file-000\.txt/ }).click();
  await page.keyboard.press("End");
  await page.getByRole("treeitem", { name: /file-079\.txt/ }).click();
  await page.getByRole("textbox", { name: "Describe a task" }).focus();
  await page.getByRole("treeitem", { name: /file-079\.txt/ }).focus();
  expect(await page.evaluate(() => document.scrollingElement?.scrollTop)).toBe(0);
  expect((await page.locator("header.title").boundingBox())?.y).toBe(0);

  // An icon-only button centres its icon, whichever panel styles it.
  /** How far the icon's middle is from its button's middle, in px. */
  const off = (button: ReturnType<Page["getByRole"]>) =>
    button.evaluate((b) => {
      const box = b.getBoundingClientRect();
      const icon = b.querySelector("svg")?.getBoundingClientRect();
      if (!icon) throw new Error("no icon");
      return Math.abs(icon.top + icon.height / 2 - (box.top + box.height / 2));
    });
  // A button that sets no layout of its own (Search's filter toggle).
  await page.keyboard.press("ControlOrMeta+Shift+F");
  expect(await off(page.getByRole("button", { name: "Files to include or exclude" }))).toBeLessThan(0.5);
  // A component's own button, not the browser's grey one (the keep-awake cup).
  const awake = page.getByTestId("keep-awake");
  expect(await off(page.getByRole("button", { name: "Keep the computer awake while agents work" }))).toBeLessThan(0.5);
  expect(await awake.evaluate((b) => getComputedStyle(b).borderTopStyle)).not.toBe("outset");

  // A disabled button keeps a visible capsule on its box's own colour (Start
  // in the empty composer), so its label never floats in empty padding.
  const start = page.getByRole("button", { name: "Start", exact: true });
  await expect(start).toBeDisabled();
  const [own, box] = await start.evaluate((b) => [
    getComputedStyle(b).backgroundColor,
    getComputedStyle(b.closest(".compose") ?? document.body).backgroundColor,
  ]);
  expect(own).not.toBe(box);
  expect(own).not.toMatch(/^rgba\(0, 0, 0, 0\)$|^transparent$/);
});
