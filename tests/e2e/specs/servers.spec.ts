import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Locator } from "@playwright/test";
import { expect, loadProject, openSide, test } from "../test";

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

/** The longest server name; a long run's or a page's label can be longer. */
const LONG = "make-check-again-on-the-keyboard";

/** Every line's text has room to read: never a column a few letters wide. */
async function expectReadableLines(logs: Locator): Promise<void> {
  const narrowest = await logs
    .locator("li .text")
    .evaluateAll((cells) => Math.min(...cells.map((c) => c.getBoundingClientRect().width)));
  expect(narrowest).toBeGreaterThanOrEqual(120);
}

test("what a server wrote shows in the side's Logs, its errors in red", async ({ page }) => {
  const url = process.env.OVRA_URL;
  if (!url) throw new Error("OVRA_URL is not set; globalSetup did not run");
  const dir = mkdtempSync(join(tmpdir(), "ovra-logs-"));
  writeFileSync(join(dir, "README.md"), "readme\n");
  mkdirSync(join(dir, ".ovra"));
  // An unknown preset writes an error and exits with code 1.
  writeFileSync(
    join(dir, ".ovra/servers.json"),
    JSON.stringify({
      servers: [
        { name: "api", command: ["broken"], port: 5174 },
        // A long source name must not squeeze the lines (owner, 2026-12-09).
        { name: LONG, command: ["broken"], port: 5175 },
      ],
    }),
  );
  await loadProject(page, dir, url);
  await page.keyboard.press("ControlOrMeta+K");
  await page.keyboard.insertText(">dev servers");
  await page.getByRole("option", { name: /Settings\s*Servers/ }).click();
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("button", { name: "Start api", exact: true }).click();
  await settings.getByRole("button", { name: `Start ${LONG}`, exact: true }).click();
  await page.keyboard.press("Escape");
  await expect(settings).toBeHidden();

  const side = await openSide(page, { tab: "logs", width: "side" });
  const logs = side.getByTestId("side-logs");
  await expect(logs.getByText("fake starting").first()).toBeVisible();
  await expect(logs.locator("li.error")).toHaveCount(4);
  await expect(logs.locator("li.error").last()).toContainText("Exited with code 1");
  await expectReadableLines(logs);
  await openSide(page, { tab: "logs", width: "full" });
  await expectReadableLines(page.getByTestId("side-over").getByTestId("side-logs"));
  await openSide(page, { tab: "logs", width: "side" });
  await logs.getByTestId("logs-errors").click();
  await expect(logs.getByText("fake starting")).toHaveCount(0);
});
