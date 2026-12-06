import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, loadProject, openSide, test } from "../test";

/** A two-finger swipe on a trackpad: wheel events sideways, the fingers moving right when `dx` is negative. */
async function swipe(page: Page, dx: number): Promise<void> {
  for (let i = 0; i < 8; i++) await page.mouse.wheel(dx, 0);
}

/** A mouse's side button: 3 is back, 4 forward. */
async function sideButton(page: Page, button: 3 | 4): Promise<void> {
  await page.evaluate((button) => {
    for (const type of ["mousedown", "mouseup"])
      document.body.dispatchEvent(new MouseEvent(type, { button, bubbles: true, cancelable: true }));
  }, button);
}

test("Go back and Go forward walk the window's places on keys, a mouse's side buttons and a swipe", async ({
  page,
}) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-go-back-"));
  writeFileSync(join(dir, "README.md"), "readme\n");
  await loadProject(page, dir);
  const coordinator = page.getByRole("main", { name: "Coordinator" });
  const earlier = page.getByTestId("sheet");
  const side = page.getByTestId("side");
  await expect(coordinator).toBeVisible();

  await page.getByRole("navigation", { name: "Tasks" }).getByRole("button", { name: "Earlier tasks" }).click();
  await expect(earlier).toBeVisible();
  // The side opens on the project's changes, then shows Files: each tab is a place too.
  await page.getByTestId("side-tab-git").click();
  await openSide(page, { tab: "files", width: "side" });

  await page.keyboard.press("ControlOrMeta+BracketLeft");
  await expect(side.getByRole("tabpanel", { name: "Git" })).toBeVisible();
  await page.keyboard.press("ControlOrMeta+BracketLeft");
  await expect(side).toBeHidden();
  await expect(earlier).toBeVisible();
  await page.keyboard.press("ControlOrMeta+BracketLeft");
  await expect(coordinator).toBeVisible();
  await expect(earlier).toBeHidden();

  await sideButton(page, 4);
  await expect(earlier).toBeVisible();
  await page.keyboard.press("ControlOrMeta+BracketRight");
  await expect(side.getByRole("tabpanel", { name: "Git" })).toBeVisible();

  await page.mouse.move(400, 300);
  await swipe(page, -30);
  await expect(side).toBeHidden();
  await expect(earlier).toBeVisible();
  await sideButton(page, 3);
  await expect(coordinator).toBeVisible();
});
