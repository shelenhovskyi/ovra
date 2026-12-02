import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, test } from "../test";

test.use({ ui: "new" });

test("the servers view opens with its shortcut, and a defined server starts from Settings", async ({ page }) => {
  const url = process.env.OVRA_URL;
  if (!url) throw new Error("OVRA_URL is not set; globalSetup did not run");
  const dir = mkdtempSync(join(tmpdir(), "ovra-servers-"));
  writeFileSync(join(dir, "README.md"), "readme\n");
  mkdirSync(join(dir, ".ovra"));
  // `ready` is the fake servers' preset that gets ready at once.
  writeFileSync(
    join(dir, ".ovra/servers.json"),
    JSON.stringify({ servers: [{ name: "web", command: ["ready"], port: 5173 }] }),
  );
  await loadProject(page, dir, url);
  await expect(page.getByTestId("project-name")).toBeVisible();

  // The Servers view opens over the centre with its shortcut and gets the focus.
  await page.keyboard.press("ControlOrMeta+Alt+KeyS");
  const view = page.getByRole("dialog", { name: "Servers" });
  await expect(view.getByRole("heading", { name: "Servers", exact: true })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(view).toBeHidden();

  // Defined and started in Settings > Servers: a started server's row offers to show it.
  await page.keyboard.press("ControlOrMeta+K");
  await page.keyboard.insertText(">dev servers");
  await page.getByRole("option", { name: /Settings\s*Servers/ }).click();
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("button", { name: "Start web", exact: true }).click();
  await expect(settings.getByRole("button", { name: "Show web", exact: true })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(settings).toBeHidden();
  // The view lists it as started too.
  await page.keyboard.press("ControlOrMeta+Alt+KeyS");
  await expect(view.getByRole("button", { name: "Show web", exact: true })).toBeVisible();
});
