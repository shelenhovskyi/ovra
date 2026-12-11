import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { offCentreIcons } from "../centred";
import { expect, expectAccessible, loadProject, openByPath, shortcutLabel, skipFirstTask, test } from "../test";

function daemonUrl(): URL {
  const raw = process.env.OVRA_URL;
  if (!raw) throw new Error("OVRA_URL is not set; globalSetup did not run");
  return new URL(raw);
}

test("UI connects to the headless core, shows the first run and refuses a wrong token", { tag: "@journey" }, async ({
  page,
}) => {
  await page.goto(daemonUrl().href);
  const first = page.getByTestId("first-run");
  await expect(first.getByRole("heading", { name: "Welcome to Ovra" })).toBeVisible();
  // No project yet: no list, no centre.
  await expect(page.getByRole("navigation", { name: "Tasks" })).toHaveCount(0);
  // Whether Claude is ready shows before any project is open, as plain facts.
  await expect(first.getByTestId("step-agent")).toContainText("Claude is ready");
  await expect(first.getByTestId("step-agent")).not.toContainText("How to fix");
  // One primary action; typing a path is tucked away.
  const projects = page.getByTestId("project-list");
  await expect(projects.getByRole("button", { name: /^Choose folder…/ })).toBeVisible();
  await expect(projects.getByRole("button", { name: "Type a path instead" })).toBeVisible();
  await expect(projects.getByRole("textbox")).toHaveCount(0);
  // A control without styles of its own takes the hand and does not select as text; scrollbars are thin.
  const look = await page.evaluate(() => {
    const probe = document.body.appendChild(document.createElement("button"));
    const style = getComputedStyle(probe);
    const seen = [style.cursor, style.userSelect, style.scrollbarWidth];
    probe.remove();
    return seen;
  });
  expect(look).toEqual(["pointer", "none", "thin"]);

  // A wrong token is refused: the server answers but refuses the token, as
  // after a restart, so the window says so and stops retrying.
  const wrong = daemonUrl();
  wrong.searchParams.set("token", "wrong");
  await page.goto(wrong.href);
  await expect(page.getByRole("alert")).toContainText("Ovra was restarted");
});

test("Choose folder shows the folder browser in a browser tab, which opens the chosen folder on the Coordinator", {
  tag: "@journey",
}, async ({ page }) => {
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
  await expectAccessible(page, "in the folder browser", "[data-testid=folder-browser]");
  await page.keyboard.press("Enter");
  await expect(browser).toBeHidden();
  // On a first run (no project known yet) the folder's step offers a first task; the project opens without one too.
  await skipFirstTask(page);
  // The project opens on the Coordinator, its box ready; the list's Coordinator row is the selected one.
  await expect(page.getByTestId("project-name")).toContainText("app");
  await expect(page.getByRole("main", { name: "Coordinator" })).toBeVisible();
  const row = page.getByRole("navigation", { name: "Tasks" }).getByRole("button", { name: /^Coordinator/ });
  await expect(row).toHaveAttribute("aria-current", "page");
  // Headless mode runs in a browser tab, so the row's tooltip names the browser-safe key for the Coordinator.
  expect(await row.getAttribute("title")).toContain(shortcutLabel("Alt+N"));
  // Alt+P goes to a file of the project.
  await page.keyboard.press("Alt+P");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await expect(palette.getByRole("option", { name: "main.rs" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(palette).toBeHidden();
});

test("the project name switches projects, each open one is a block, closing one shows the next, all survive a reload", async ({
  page,
}) => {
  const first = mkdtempSync(join(tmpdir(), "ovra-switch-a-"));
  const second = mkdtempSync(join(tmpdir(), "ovra-switch-b-"));
  writeFileSync(join(first, "a.md"), "a\n");
  writeFileSync(join(second, "b.md"), "b\n");
  await page.goto(daemonUrl().href);
  await openByPath(page, second);
  const name = page.getByTestId("project-name");
  const centre = page.getByRole("main", { name: "Coordinator" });
  await expect(name).toContainText(basename(second));
  await expect(centre).toBeVisible();

  // Close project goes back to the start; another folder opens from there.
  await name.click();
  await page.getByRole("menuitem", { name: "Close project" }).click();
  await expect(page.getByTestId("project-list")).toBeVisible();
  await openByPath(page, first);
  await expect(name).toContainText(basename(first));

  // A browser tab has no folder dialog: Open a folder… shows Ovra's folder
  // browser, and the project stays open until a new folder opens.
  const browser = page.getByRole("dialog", { name: "Choose a folder" });
  await name.click();
  await page.getByRole("menuitem", { name: "Open a folder…" }).click();
  await expect(browser).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(browser).toBeHidden();
  await expect(name).toBeFocused();
  await expect(name).toContainText(basename(first));

  // Back to the other one with the keyboard: the menu lists it under Recent projects.
  await name.focus();
  await page.keyboard.press("ArrowDown");
  const menu = page.getByRole("menu", { name: /switch project/ });
  await expect(menu.getByRole("menuitem").first()).toBeFocused();
  await menu.getByRole("menuitem", { name: basename(second) }).press("Enter");
  await expect(name).toContainText(basename(second));
  await expect(name).toBeFocused();

  // Both are open now: each is a block in the list, and the blocks survive a reload.
  const list = page.getByRole("navigation", { name: "Tasks" });
  const blocks = list.getByRole("region");
  await expect(blocks).toHaveCount(2);
  // Each head's name and Coordinator line run to the chevron: no hidden button or inset keeps room between them.
  // Measured to what shows (the chevron), not to its button's edge.
  // A quiet project (no tasks here) is one line with no chevron: its name runs to the line's end.
  const gaps = () =>
    blocks.locator(".head").evaluateAll((heads) =>
      heads.map((head) => {
        const text = head.querySelector(".two")?.getBoundingClientRect();
        const quiet = head.closest(".quiet") !== null;
        const next = quiet
          ? { left: head.getBoundingClientRect().right }
          : head.querySelector(".fold .chevron")?.getBoundingClientRect();
        return text && next ? Math.round(next.left - text.right) : -1;
      }),
    );
  // Polled: a block that turns quiet narrows its chevron away over --dur-3.
  await expect.poll(async () => (await gaps()).map((gap) => gap >= 0 && gap <= 8)).toEqual([true, true]);
  // The chevron's fill keeps the block's inset above it and beside it alike (owner, 2026-12-10).
  const insets = () =>
    list.locator(".block:not(.quiet) .fold").evaluateAll((folds) =>
      folds.map((fold) => {
        const box = fold.getBoundingClientRect();
        const block = fold.closest(".block")?.getBoundingClientRect();
        return block ? Math.round(box.top - block.top) - Math.round(block.right - box.right) : NaN;
      }),
    );
  // A kept draft makes the window's block a card.
  await centre.getByRole("textbox").first().fill("Tidy the readme");
  await expect.poll(async () => await insets()).toEqual([0]);
  // The chevron in the middle of its fill, across and down: no browser padding squeezes it to one side (owner, 2026-12-11).
  expect(await page.evaluate(offCentreIcons, 'nav[aria-label="Tasks"]')).toEqual([]);
  await page.reload();
  await expect(name).toContainText(basename(second));
  await expect(centre).toBeVisible();
  await expect(blocks).toHaveCount(2);

  // Sort projects… on a head's More orders the blocks by name.
  const labels = () => blocks.evaluateAll((all) => all.map((b) => b.getAttribute("aria-label") ?? ""));
  const names = async () => (await labels()).map((l) => (l.includes(basename(first)) ? "a" : "b"));
  const head = (n: number) => blocks.nth(n).locator(".who");
  await head(0).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Sort projects…" }).click();
  await page.getByRole("menuitemcheckbox", { name: "By name" }).click();
  await expect.poll(names).toEqual(["a", "b"]);

  // A head dragged by the pointer onto the other block goes before it, and the order is the person's own
  // again (Manually), kept after a reload. The pointer carries it: the app's web view never drops an HTML
  // drag (kit/press-drag.ts).
  const from = await head(1).boundingBox();
  const to = await head(0).boundingBox();
  if (!from || !to) throw new Error("no block heads");
  await page.mouse.move(from.x + 20, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(to.x + 20, to.y + to.height / 2, { steps: 4 });
  await expect(list.locator(".block.over")).toHaveCount(1);
  await page.mouse.up();
  await expect.poll(names).toEqual(["b", "a"]);
  // The release was the drag's, not a click that opened the dragged head's Coordinator.
  await expect(list.locator(".block.over")).toHaveCount(0);
  await page.reload();
  await expect.poll(names).toEqual(["b", "a"]);
  await head(0).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Sort projects…" }).click();
  await expect(page.getByRole("menuitemcheckbox", { name: "Manually (drag to reorder)" })).toHaveAttribute(
    "aria-checked",
    "true",
  );
  await page.keyboard.press("Escape");

  // Closing the window's project shows the next block's, the list staying on screen all along;
  // closing the last goes back to the start, remembered too.
  await page.evaluate(() => {
    const seen = { gone: false };
    (window as unknown as { listSeen: typeof seen }).listSeen = seen;
    new MutationObserver(() => {
      if (!document.querySelector('nav[aria-label="Tasks"]')) seen.gone = true;
    }).observe(document.body, { childList: true, subtree: true });
  });
  await name.click();
  await page.getByRole("menuitem", { name: "Close project" }).click();
  await expect(name).toContainText(basename(first));
  await expect(blocks).toHaveCount(0);
  expect(await page.evaluate(() => (window as unknown as { listSeen: { gone: boolean } }).listSeen.gone)).toBe(false);
  await name.click();
  await page.getByRole("menuitem", { name: "Close project" }).click();
  const projects = page.getByTestId("project-list");
  await expect(projects).toBeVisible();
  await page.reload();
  await expect(projects).toBeVisible();
  await expect(name).toBeHidden();
});

test("Settings opens over the open file and closes on its key; a file picked in the palette gets the focus", async ({
  page,
}) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-view-"));
  writeFileSync(join(dir, "a.txt"), "alpha\n");
  writeFileSync(join(dir, "b.txt"), "beta\n");
  await loadProject(page, dir, undefined, { side: { tab: "files", width: "full" } });
  const code = page.getByTestId("side-over");
  await code.getByRole("treeitem", { name: /a\.txt/ }).dblclick();

  const tabs = code.getByRole("tablist", { name: "Open files" });
  const settings = page.getByRole("dialog", { name: "Settings" });
  // Settings is a window over the app: the file and its tab stay; the key that opened it closes it.
  await page.keyboard.press("ControlOrMeta+Comma");
  await expect(settings).toBeVisible();
  await expect(code.locator("#ovra-tabpanel")).toBeVisible();
  await page.keyboard.press("ControlOrMeta+Comma");
  await expect(settings).toBeHidden();

  // A file picked in the palette while Settings is open gets the focus.
  await page.keyboard.press("ControlOrMeta+Comma");
  await expect(settings).toBeVisible();
  await page.keyboard.press("Alt+P");
  await page.getByRole("dialog", { name: "Command palette" }).getByRole("combobox").fill("b.txt");
  await page.keyboard.press("Enter");
  await expect(settings).toBeHidden();
  await expect(tabs.getByRole("tab", { name: /b\.txt/ })).toHaveAttribute("aria-selected", "true");
  await expect(code.locator("#ovra-tabpanel")).toBeFocused();
});
