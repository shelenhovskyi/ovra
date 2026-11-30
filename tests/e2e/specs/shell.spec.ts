import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { expect, expectAccessible, openByPath, shortcutLabel, test } from "../test";

function daemonUrl(): URL {
  const raw = process.env.OVRA_URL;
  if (!raw) throw new Error("OVRA_URL is not set; globalSetup did not run");
  return new URL(raw);
}

test("UI connects to the headless core, shows the start screen and refuses a wrong token", async ({ page }) => {
  await page.goto(daemonUrl().href);
  await expect(page.getByRole("heading", { name: "Ovra" })).toBeVisible();
  await expect(page.getByTestId("status")).toHaveText("Connected");
  await expect(page.getByTestId("status")).toHaveAttribute("title", /^ovra \d+\.\d+\.\d+ \(headless\)$/);
  // No tree yet, so no "File tree" heading.
  await expect(page.getByTestId("sidebar")).not.toContainText("File tree");
  // On the start screen the start page takes the main area's place, and there is no rail.
  await expect(page.getByTestId("main")).toBeHidden();
  // The sidebar starts on the project list.
  const projects = page.getByTestId("project-list");
  await expect(projects.getByRole("heading", { name: "Open a project" })).toBeVisible();
  // One primary action; typing a path is tucked away.
  await expect(projects.getByRole("button", { name: /^Choose folder…/ })).toBeVisible();
  await expect(projects.getByRole("button", { name: "Type a path instead" })).toBeVisible();
  await expect(projects.getByRole("textbox")).toHaveCount(0);
  await expect(page.getByRole("navigation", { name: "Views" })).toBeHidden();
  // Whether Claude is ready shows before any project is open.
  // Ready is plain facts with quiet actions, not a repair form.
  const claude = page.getByTestId("claude-status");
  await expect(claude).toContainText("is ready");
  await expect(claude.getByRole("button", { name: "Set path…" })).toBeVisible();
  await expect(claude).not.toContainText("How to fix");

  // A wrong token is refused.
  const wrong = daemonUrl();
  wrong.searchParams.set("token", "wrong");
  await page.goto(wrong.href);
  await expect(page.getByTestId("status")).toHaveText(/^Core unavailable/);
  // The server answers but refuses the token, as after a restart: say so and stop retrying.
  await expect(page.getByRole("heading", { name: "Ovra was restarted" })).toBeVisible();
});

test("Choose folder shows the folder browser in a browser tab, which opens the chosen folder", async ({ page }) => {
  const base = mkdtempSync(join(tmpdir(), "ovra-choose-"));
  for (const dir of ["app", "docs", ".hidden"]) mkdirSync(join(base, dir));
  writeFileSync(join(base, "app", "main.rs"), "fn main() {}\n");
  await page.goto(daemonUrl().href);
  await page
    .getByTestId("project-list")
    .getByRole("button", { name: /^Choose folder…/ })
    .click();
  const browser = page.getByRole("dialog", { name: "Choose a folder" });
  // It starts in the home folder; a typed path goes there.
  await expect(browser).toBeVisible();
  const path = browser.getByRole("textbox", { name: "Folder path" });
  // Filled only once the home folder is shown: `fill` selects the text and
  // types over it in two steps, and the home path arriving in between would
  // stay in front of what it types.
  await expect(path).not.toHaveValue("");
  await path.fill(base);
  await page.keyboard.press("Enter");
  const folders = browser.getByRole("listbox");
  await expect(folders.getByRole("option")).toHaveText(["app", "docs"]);
  await page.keyboard.press("ArrowDown");
  await expect(folders.getByRole("option", { name: "app" })).toHaveAttribute("aria-selected", "true");
  await expectAccessible(page, "in the folder browser");
  await page.keyboard.press("Enter");
  await expect(browser).toBeHidden();
  await expect(page.getByRole("treeitem", { name: /main\.rs/ })).toBeVisible();
});

test("with no file open, the main area offers the next steps", async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-start-"));
  writeFileSync(join(dir, "README.md"), "readme\n");
  await page.goto(daemonUrl().href);
  await openByPath(page, dir);
  await expect(page.getByRole("treeitem", { name: /README\.md/ })).toBeVisible();

  const start = page.getByTestId("start");
  await expect(start.getByRole("heading")).toHaveText(basename(dir));
  // A control without styles of its own takes the arrow and does not select as text; scrollbars are thin.
  const look = await page.evaluate(() => {
    const probe = document.body.appendChild(document.createElement("button"));
    const style = getComputedStyle(probe);
    const seen = [style.cursor, style.userSelect, style.scrollbarWidth];
    probe.remove();
    return seen;
  });
  expect(look).toEqual(["default", "none", "thin"]);
  // Headless mode runs in a browser tab, so the browser-safe key is shown.
  await start.getByRole("button", { name: /Find a file/ }).click();
  await expect(page.getByRole("dialog", { name: "Command palette" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(start.getByRole("button", { name: /Find a file/ })).toContainText(shortcutLabel("Alt+P"));
  await expect(start.getByRole("button")).toHaveCount(2);
});

test("the project name switches projects, opens another folder and survives a reload", async ({ page }) => {
  const first = mkdtempSync(join(tmpdir(), "ovra-switch-a-"));
  const second = mkdtempSync(join(tmpdir(), "ovra-switch-b-"));
  writeFileSync(join(first, "a.md"), "a\n");
  writeFileSync(join(second, "b.md"), "b\n");
  await page.goto(daemonUrl().href);
  await openByPath(page, first);
  await expect(page.getByRole("treeitem", { name: /a\.md/ })).toBeVisible();

  // A browser tab has no folder dialog: Open a folder… shows Ovra's folder
  // browser, and the project stays open until the new folder opens.
  const name = page.getByTestId("project-name");
  const browser = page.getByRole("dialog", { name: "Choose a folder" });
  await name.click();
  await page.getByRole("menuitem", { name: "Open a folder…" }).click();
  await expect(browser).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(browser).toBeHidden();
  await expect(name).toBeFocused();
  await expect(page.getByRole("treeitem", { name: /a\.md/ })).toBeVisible();
  await name.click();
  await page.getByRole("menuitem", { name: "Open a folder…" }).click();
  const path = browser.getByRole("textbox", { name: "Folder path" });
  // Once the home folder is shown, as in the test above.
  await expect(path).not.toHaveValue("");
  await path.fill(second);
  await page.keyboard.press("Enter");
  // It holds files only; Open opens the folder shown.
  await expect(browser.getByTestId("folder-target")).toHaveText(second);
  await expect(browser).toContainText("No folders here.");
  await browser.getByRole("button", { name: "Open", exact: true }).click();
  await expect(page.getByRole("treeitem", { name: /b\.md/ })).toBeVisible();

  // Back to the first one with the keyboard: the menu lists it under Recent projects.
  await name.focus();
  await page.keyboard.press("ArrowDown");
  const menu = page.getByRole("menu", { name: /switch project/ });
  await expect(menu.getByRole("menuitem").first()).toBeFocused();
  await menu.getByRole("menuitem", { name: basename(first) }).press("Enter");
  await expect(page.getByRole("treeitem", { name: /a\.md/ })).toBeVisible();
  await expect(name).toBeFocused();

  await page.reload();
  await expect(name).toContainText(basename(first));
  await expect(page.getByRole("treeitem", { name: /a\.md/ })).toBeVisible();

  // Closing the project is remembered too.
  await name.click();
  await page.getByRole("menuitem", { name: "Close project" }).click();
  const projects = page.getByTestId("project-list");
  await expect(projects).toBeVisible();
  await page.reload();
  await expect(projects).toBeVisible();
  await expect(name).toBeHidden();
});

test("Settings opens over the open file, a view keeps the open tabs in sight, and the file's tab or the palette go back", async ({
  page,
}) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-view-"));
  writeFileSync(join(dir, "a.txt"), "alpha\n");
  writeFileSync(join(dir, "b.txt"), "beta\n");
  await page.goto(daemonUrl().href);
  await openByPath(page, dir);
  await page.getByRole("treeitem", { name: /a\.txt/ }).dblclick();

  const tabs = page.getByRole("tablist", { name: "Open files" });
  const settings = page.getByRole("dialog", { name: "Settings" });
  // Settings is a window over the app: the file and its tab stay; the key that opened it closes it.
  await page.keyboard.press("ControlOrMeta+Comma");
  await expect(settings).toBeVisible();
  await expect(page.getByTestId("view-tab")).toHaveCount(0);
  await expect(page.locator("#ovra-tabpanel")).toBeVisible();
  await page.keyboard.press("ControlOrMeta+Comma");
  await expect(settings).toBeHidden();

  // A view (the Audit log) shows as one more tab; the tab of the file already open brings it back.
  const audit = page.getByRole("region", { name: "Audit log" });
  await page.keyboard.press("Alt+ControlOrMeta+KeyL");
  await expect(page.getByTestId("view-tab")).toHaveText("Audit log");
  await expect(tabs.getByRole("tab", { name: "a.txt" })).toBeVisible();
  await tabs.getByRole("tab", { name: "a.txt" }).click();
  await expect(audit).toBeHidden();

  // A file picked in the palette while Settings is open gets the focus.
  await page.keyboard.press("ControlOrMeta+Comma");
  await expect(settings).toBeVisible();
  await page.keyboard.press("Alt+P");
  await page.getByRole("combobox").fill("b.txt");
  await page.keyboard.press("Enter");
  await expect(settings).toBeHidden();
  await expect(tabs.getByRole("tab", { name: /b\.txt/ })).toHaveAttribute("aria-selected", "true");
  await expect(page.locator("#ovra-tabpanel")).toBeFocused();
});
