import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, expectAccessible, loadProject, test } from "../test";

test("light or dark and a theme are chosen in Settings, show on the whole window and survive a reload", async ({
  page,
}) => {
  await page.emulateMedia({ colorScheme: "light" });
  await loadProject(page, mkdtempSync(join(tmpdir(), "ovra-themes-")));
  const html = page.locator("html");
  await expect(html).toHaveAttribute("data-scheme", "light");

  await page.getByTestId("open-settings").click();
  const settings = page.getByRole("dialog", { name: "Settings" });
  await settings.getByRole("navigation", { name: "Settings panes" }).getByRole("button", { name: "General" }).click();
  await settings.getByTestId("appearance").getByRole("radio", { name: "Dark" }).click();
  await expect(html).toHaveAttribute("data-scheme", "dark");
  const page_ = () => html.evaluate((el) => getComputedStyle(el).getPropertyValue("--page").trim());
  expect(await page_()).toBe("#121110");

  await settings.getByTestId("theme-graphite").click();
  await expect(html).toHaveAttribute("data-theme", "graphite");
  expect(await page_()).toBe("#0b0b0c");
  // The window fades to the theme (shell/scheme-fade.ts): axe reads the colours once settled.
  await expect(html).not.toHaveAttribute("data-scheme-fade");
  await expectAccessible(page, "Settings > General in Graphite, dark", '[role="dialog"]');

  // Editing a built-in theme makes the person's own copy; the window shows each change.
  await settings.getByTestId("edit-theme").click();
  await expect(settings.getByRole("heading", { name: "Themes" })).toBeVisible();
  await settings.getByTestId("edit-scheme").getByRole("radio", { name: "Dark" }).click();
  await settings.getByTestId("colour-accent").evaluate((el: HTMLInputElement) => {
    el.value = "#203040";
    el.dispatchEvent(new Event("input", { bubbles: true }));
  });
  await expect(settings.getByTestId("theme-name")).toHaveValue("Graphite (mine)");
  await expect(settings.getByTestId("theme-problems")).toContainText("Accent on the surfaces");
  await settings.getByTestId("fix-theme").click();
  await expect(settings.getByTestId("theme-problems")).toBeHidden();
  const accent = await html.evaluate((el) => getComputedStyle(el).getPropertyValue("--accent").trim());
  expect(accent).not.toBe("#203040");

  await page.reload();
  await expect(html).toHaveAttribute("data-scheme", "dark");
  await expect(html).toHaveAttribute("data-theme", /^own-/);
  expect(await html.evaluate((el) => getComputedStyle(el).getPropertyValue("--accent").trim())).toBe(accent);
});
