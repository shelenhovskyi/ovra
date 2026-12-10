import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { expect, loadProject, openSide, test } from "../test";

/** How far the icon's middle is from its button's middle, in px. */
function iconOffset(button: Locator): Promise<number> {
  return button.evaluate((b) => {
    const box = b.getBoundingClientRect();
    const icon = b.querySelector("svg")?.getBoundingClientRect();
    if (!icon) throw new Error("no icon");
    return Math.abs(icon.top + icon.height / 2 - (box.top + box.height / 2));
  });
}

/** Where `element` is, rounded to whole pixels. */
async function at(element: Locator): Promise<number[]> {
  const box = await element.boundingBox();
  return [box?.x, box?.y, box?.width, box?.height].map((n) => Math.round(n ?? -1));
}

/** The page's own scroll and the top bar's place: the window never scrolls. */
async function expectNoScroll(page: Page): Promise<void> {
  expect(await page.evaluate(() => document.scrollingElement?.scrollTop)).toBe(0);
  expect((await page.getByTestId("top-bar").boundingBox())?.y).toBe(0);
}

test("the window never scrolls, the list holds still as the side opens and widens, and the side's tab and file survive a reload", {
  tag: "@look",
}, async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 600 });
  const dir = mkdtempSync(join(tmpdir(), "ovra-layout-"));
  for (let i = 0; i < 80; i++) writeFileSync(join(dir, `file-${String(i).padStart(3, "0")}.txt`), `${i}\n`);
  await loadProject(page, dir);
  const list = page.getByRole("navigation", { name: "Tasks" });
  await expect(page.getByRole("main", { name: "Coordinator" })).toBeVisible();
  const listAt = await at(list);

  // The side opens beside the centre (closed by default); the list does not move.
  const side = await openSide(page, { tab: "files", width: "side" });
  await expect(side.getByRole("tree", { name: "Files" })).toBeVisible();
  expect(await at(list)).toEqual(listAt);
  // The tree only renders rows near its viewport: End scrolls the last one in.
  await side.getByRole("treeitem", { name: /file-000\.txt/ }).click();
  await page.keyboard.press("End");
  await side.getByRole("treeitem", { name: /file-079\.txt/ }).click();
  await page.getByRole("textbox", { name: "Tell the Coordinator what to do" }).focus();
  await side.getByRole("treeitem", { name: /file-079\.txt/ }).focus();
  await expectNoScroll(page);
  // Closed and opened again, the tree comes back where it was, its rows drawn (it used to come back empty).
  await page.getByRole("button", { name: "Hide the side" }).click();
  await expect(side).toBeHidden();
  await page.getByTestId("side-tab-files").click();
  await expect(side.getByRole("treeitem", { name: /file-079\.txt/ })).toBeInViewport();

  // The handle beside the side: dragged, the side widens and stays so after a reload; a double click resets it.
  const handle = page.getByRole("separator", { name: "Resize the side" });
  const before = (await side.boundingBox())?.width ?? 0;
  const grip = await handle.boundingBox();
  if (!grip) throw new Error("no handle");
  await page.mouse.move(grip.x + grip.width / 2, grip.y + 200);
  await page.mouse.down();
  await page.mouse.move(grip.x - 120, grip.y + 200, { steps: 4 });
  await page.mouse.up();
  await expect
    .poll(async () => (await side.boundingBox())?.width ?? 0, { intervals: [25] })
    .toBeGreaterThan(before + 100);
  const dragged = (await side.boundingBox())?.width ?? 0;
  await page.reload();
  await expect
    .poll(async () => Math.round((await side.boundingBox())?.width ?? 0), { intervals: [25] })
    .toBe(Math.round(dragged));
  await handle.dblclick();
  await expect
    .poll(async () => Math.round((await side.boundingBox())?.width ?? 0), { intervals: [25] })
    .toBe(Math.round(before));

  // Full lies over the list and the centre, which stay where they were under it; Esc steps back.
  await page.keyboard.press("ControlOrMeta+Shift+Enter");
  const over = page.getByRole("dialog", { name: "Your project: Files" });
  await expect(over.getByRole("tab", { name: /file-079\.txt/ })).toBeVisible();
  expect(await at(list)).toEqual(listAt);
  const overAt = await at(over);
  expect(overAt[0]).toBeLessThanOrEqual(listAt[0] ?? 0);
  await expectNoScroll(page);
  // An icon-only button centres its icon, whichever panel styles it (Search's filter toggle).
  await over.getByRole("button", { name: "Search in files" }).click();
  expect(await iconOffset(over.getByRole("button", { name: "Files to include or exclude" }))).toBeLessThan(0.5);
  await over.getByTestId("code-back-files").click();
  await page.keyboard.press("Escape");
  await expect(over).toBeHidden();
  await expect(side.getByRole("button", { name: "Hide the side" })).toBeVisible();

  // A disabled button keeps a visible capsule on its box's own colour (Start
  // in the empty Coordinator box), so its label never floats in empty padding.
  const start = page.getByRole("button", { name: "Start", exact: true });
  await expect(start).toBeDisabled();
  const [own, box] = await start.evaluate((b) => [
    getComputedStyle(b).backgroundColor,
    getComputedStyle(b.closest(".msg-field") ?? document.body).backgroundColor,
  ]);
  expect(own).not.toBe(box);
  expect(own).not.toMatch(/^rgba\(0, 0, 0, 0\)$|^transparent$/);

  // Settings, in the top bar, opens as a window over the app; Escape closes it and gives the gear its focus back.
  const gear = page.getByTestId("open-settings");
  await gear.click();
  const settings = page.getByRole("dialog", { name: "Settings" });
  await expect(settings.getByRole("searchbox", { name: "Search settings" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(settings).toBeHidden();
  await expect(gear).toBeFocused();
  // Esc with nothing over the window closes the side.
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("side")).toBeHidden();
  // The list hidden with the side closed: the conversation takes the list's room (it used to shrink to 0 px).
  await page.getByTestId("layout-list").click();
  await expect(list).toBeHidden();
  expect((await at(page.getByTestId("centre-place")))[2]).toBeGreaterThan(1000);
  await page.getByTestId("layout-list").click();
  await expect(list).toBeVisible();
  await page.keyboard.press("ControlOrMeta+Shift+P");
  await page.getByRole("combobox", { name: "Type a command" }).fill("Show or hide the side");
  await page.keyboard.press("Enter");

  // A reload brings back the side on its tab and the open file.
  await page.reload();
  const again = page.getByTestId("side");
  await expect(page.getByTestId("side-tab-files")).toHaveAttribute("aria-selected", "true");
  await expect(again.getByRole("tab", { name: /file-079\.txt/ })).toBeVisible();
  expect(await at(list)).toEqual(listAt);
});

test("in the smallest window the side takes the centre's place and a menu stays inside its island", {
  tag: "@look",
}, async ({ page }) => {
  await page.setViewportSize({ width: 640, height: 400 });
  const dir = mkdtempSync(join(tmpdir(), "ovra-layout-small-"));
  writeFileSync(join(dir, "README.md"), "notes\n");
  await loadProject(page, dir);
  const coordinator = page.getByRole("main", { name: "Coordinator" });
  await expect(coordinator).toBeVisible();

  // The access menu opened beside the list moves into the centre's island instead of being cut by it.
  await coordinator.getByTestId("coordinator-more").click();
  await page.getByRole("menuitem", { name: "Set up the Coordinator…" }).click();
  await page.getByTestId("setup-access").click();
  const menu = page.getByRole("dialog", { name: "Access" });
  await expect(menu).toBeVisible();
  const [island, box] = [await at(page.getByTestId("centre-place")), await at(menu)];
  expect(box[0]).toBeGreaterThanOrEqual(island[0] ?? 0);
  expect((box[0] ?? 0) + (box[2] ?? 0)).toBeLessThanOrEqual((island[0] ?? 0) + (island[2] ?? 0));
  await page.keyboard.press("Escape");
  await page.getByTestId("setup-back").click();

  // The side cannot sit beside a usable conversation here: it takes the centre's place, its close on its first line.
  const side = await openSide(page, { tab: "files", width: "side" });
  await expect(coordinator).toBeHidden();
  const close = side.getByRole("button", { name: "Hide the side" });
  expect(((await close.boundingBox())?.y ?? 99) - ((await side.boundingBox())?.y ?? 0)).toBeLessThan(16);
  await close.click();
  await expect(coordinator).toBeVisible();
});

test("in a narrow window (400% zoom) the task list is a drawer and the centre keeps the width", {
  tag: "@look",
}, async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 640 });
  const dir = mkdtempSync(join(tmpdir(), "ovra-layout-drawer-"));
  writeFileSync(join(dir, "README.md"), "notes\n");
  await loadProject(page, dir);
  const centre = page.getByTestId("centre-place");
  await expect(centre).toBeVisible();
  // Nothing beside the centre but the side's rail: it spans the window but for the rail and the islands' gaps.
  const rail = (await at(page.getByTestId("side-rail")))[2] ?? 0;
  expect(rail).toBeLessThanOrEqual(40);
  expect((await at(centre))[2] ?? 0).toBeGreaterThan(360 - 40 - rail);
  const tasks = page.getByTestId("list-drawer-button");
  await tasks.click();
  await expect(tasks).toHaveAttribute("aria-expanded", "true");
  const row = page.locator('#task-list-drawer [data-row^="coordinator"]').first();
  await expect(row).toBeVisible();
  await expect(page.locator("#task-list-drawer")).toContainText(/./);
  // Escape gives the focus back to Tasks; choosing a row closes the drawer too.
  await page.keyboard.press("Escape");
  await expect(tasks).toHaveAttribute("aria-expanded", "false");
  await expect(tasks).toBeFocused();
  await tasks.click();
  await row.click();
  await expect(tasks).toHaveAttribute("aria-expanded", "false");
  await expect(row).toBeHidden();
  await expectNoScroll(page);
});

test("the line between the side's files and the open file is dragged, and stays after a reload", {
  tag: "@look",
}, async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-layout-panes-"));
  writeFileSync(join(dir, "README.md"), "notes\n");
  await loadProject(page, dir);
  const side = await openSide(page, { tab: "files", width: "side" });
  await side.getByRole("treeitem", { name: /README\.md/ }).dblclick();
  const files = side.getByRole("region", { name: "Project files, search and git" });
  const line = side.getByRole("separator", { name: "Resize the files and the editor" });
  await expect(line).toBeVisible();
  const before = (await files.boundingBox())?.height ?? 0;
  const box = (await line.boundingBox()) ?? { x: 0, y: 0, width: 0, height: 0 };
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2 + 80, { steps: 4 });
  await page.mouse.up();
  const after = (await files.boundingBox())?.height ?? 0;
  expect(after).toBeGreaterThan(before + 60);
  await page.reload();
  await expect(files).toBeVisible();
  // The side lays out over a frame or two after it shows (WebKit under load read it mid-way).
  await expect.poll(async () => Math.abs(((await files.boundingBox())?.height ?? 0) - after)).toBeLessThan(4);

  // At a width that rounds down to 640 px the files still sit above the editor and the two fill
  // the side to its foot (the dragged rows once landed beside each other, leaving half the side empty).
  const sheet = side.getByTestId("code-sheet");
  await sheet.evaluate((el) => {
    (el.closest("[data-bleed]") as HTMLElement).style.width = "640.3px";
  });
  const editor = side.getByRole("region", { name: "Editor" });
  const bottom = async (at: Locator) =>
    Math.round(((await at.boundingBox()) ?? { y: 0, height: 0 }).y + ((await at.boundingBox())?.height ?? 0));
  await expect.poll(() => bottom(editor), { intervals: [25] }).toBe(await bottom(sheet));
  expect(Math.round((await files.boundingBox())?.width ?? 0)).toBe(Math.round((await sheet.boundingBox())?.width ?? 0));

  // One press under the files closes the open file: the files take the whole height.
  await side.getByRole("button", { name: "Close all tabs" }).click();
  await expect(editor).toBeHidden();
  expect(await bottom(files)).toBe(await bottom(sheet));
});
