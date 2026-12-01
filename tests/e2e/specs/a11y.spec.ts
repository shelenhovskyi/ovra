import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { clickWhenArmed, expect, expectAccessible, loadProject, stopAgents, test } from "../test";

// axe on the screens every session passes through, in each look a person can
// ask the system for. The agent, review, git and Focus flows run it in their
// own tests (agents.spec.ts, git.spec.ts), where those screens are reached.
// One test, so the page starts once.
test("the start screen, an open file and the palette pass axe in every look; forced colors keep focus rings", async ({
  page,
}) => {
  await page.emulateMedia({ colorScheme: "dark" });
  await page.goto(process.env.OVRA_URL ?? "");
  await expect(page.getByRole("heading", { name: "Open a project" })).toBeVisible();
  await expect(page.getByTestId("claude-status")).toContainText("is ready");
  // The project list is the page's main content until a project opens.
  await expect(page.getByRole("main")).toContainText("Open a project");
  await expectAccessible(page, "on the start screen");
  await page.emulateMedia({ colorScheme: "light", contrast: "more" });
  await expectAccessible(page, "on the start screen, light, increased contrast");

  const dir = mkdtempSync(join(tmpdir(), "ovra-a11y-"));
  writeFileSync(join(dir, "README.md"), "# Notes\n\nSome text.\n");
  writeFileSync(join(dir, "main.rs"), 'fn main() {\n    println!("hi");\n}\n');
  await page.emulateMedia({ colorScheme: "light", contrast: "no-preference" });
  await loadProject(page, dir);
  await page.getByRole("treeitem", { name: /main\.rs/ }).dblclick();
  await expect(page.getByRole("tab", { name: "main.rs" })).toBeVisible();
  await expect(page.getByTestId("main")).toContainText("println");
  // The tab list holds only tabs; the pointer's pin and close buttons are not read out.
  await expect(page.getByRole("tablist", { name: "Open files" }).getByRole("button")).toHaveCount(0);
  await expectAccessible(page, "with a file open, light");
  await page.emulateMedia({ colorScheme: "dark", contrast: "more" });
  await expectAccessible(page, "with a file open, dark, increased contrast");
  await page.keyboard.press("Alt+P");
  await expect(page.getByRole("dialog", { name: "Command palette" })).toBeVisible();
  // Checked once the files are listed, not while the list is still empty.
  await expect(page.getByRole("option").first()).toBeVisible();
  await expectAccessible(page, "with the palette open");
  await page.keyboard.press("Escape");

  // Forced colors drop box-shadow and accent fills: the splitter and the task
  // box, which ring that way, show an outline instead.
  await page.emulateMedia({ forcedColors: "active" });
  const ring = (selector: string) =>
    page.evaluate((s) => {
      const style = getComputedStyle(document.querySelector(s) as Element);
      return style.outlineStyle !== "none" && Number.parseFloat(style.outlineWidth) >= 2;
    }, selector);
  await page.getByRole("separator", { name: "Resize Agents" }).focus();
  expect(await ring(":focus-visible")).toBe(true);
  await page.getByRole("textbox", { name: "Describe a task" }).press("a");
  expect(await ring("[data-testid=agents] .compose:has(textarea:focus-visible)")).toBe(true);
});

// Every Settings page, in one pass so the page and project start once: the
// list's own pages, the pages under Safety (Trust with a hook to review),
// Agents with its extra features unfolded and Schedules, which shows only
// while it is switched on. About 2.6 s.
test("every Settings page passes axe", async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-a11y-"));
  writeFileSync(join(dir, "README.md"), "# Notes\n");
  mkdirSync(join(dir, ".claude"));
  writeFileSync(
    join(dir, ".claude", "settings.json"),
    JSON.stringify({ hooks: { Stop: [{ hooks: [{ type: "command", command: "npm run lint" }] }] } }),
  );
  await loadProject(page, dir);
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("dialog", { name: "Settings" });
  const list = settings.getByRole("navigation", { name: "Settings panes" });
  const check = async (id: string, open: () => Promise<void>) => {
    await open();
    await expect(settings.getByTestId(`settings-${id}`)).toBeVisible();
    // Only the page itself: the window around it is checked once, below.
    await expectAccessible(page, `in Settings > ${id}`, "[data-testid=settings] .pane");
  };
  const ids = await list.locator("[data-pane]").evaluateAll((rows) => rows.map((row) => row.dataset.pane ?? ""));
  expect(ids).toContain("safety");
  // The list's own pages in one call into the page; each is opened as a
  // click on its row would.
  await expectAccessible(
    page,
    "in Settings",
    "[data-testid=settings] .pane",
    ids.map((id) => ({
      name: id,
      click: `[data-testid=settings] [data-pane="${id}"]`,
      ready: `[data-testid=settings-${id}]`,
    })),
  );
  for (const id of ["trust", "rules", "network", "keys"])
    await check(id, async () => {
      await list.locator('[data-pane="safety"]').click();
      await settings.getByTestId(`safety-open-${id}`).click();
      // Checked once the project's hook is listed for review.
      if (id === "trust") await expect(settings.getByRole("heading", { name: /^Hooks/ })).toBeVisible();
    });

  await list.locator('[data-pane="claude"]').click();
  await settings.getByText("Extra features", { exact: true }).click();
  await settings.getByTestId("schedules-switch").check();
  try {
    await expectAccessible(page, "in Settings > Agents, extra features unfolded", "[data-testid=settings]");
    await check("schedules", () => list.locator('[data-pane="schedules"]').click());
  } finally {
    // The daemon is shared: other tests see Settings as they expect.
    await list.locator('[data-pane="claude"]').click();
    await settings.getByTestId("schedules-switch").uncheck();
  }
});

// The new board (plan 6.4), along one task with the fake agent: a Coordinator
// task whose three parts each ask once and then wait for review. axe runs on
// the board, Earlier, Code, the Needs you list, a sheet with an approval and
// a Review tab; the focus goes into each and back to where it came from, and
// after Allow and Keep it sits on the result line, never on the page.
test("the new board passes axe and keeps the focus along a task", async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-a11y-board-"));
  writeFileSync(join(dir, "README.md"), "teh readme\n");
  const git = (...args: string[]) => execFileSync("git", args, { cwd: dir });
  git("init", "-q", "-b", "main");
  git("config", "user.name", "e2e");
  git("config", "user.email", "e2e@example.invalid");
  git("add", ".");
  git("commit", "-q", "-m", "start");
  await page.clock.install();
  await page.addInitScript(() => localStorage.setItem("ovra.ui", "board"));
  await loadProject(page, dir);
  const board = page.getByRole("main", { name: "Board" });
  const top = page.getByTestId("top-bar");
  const sheet = page.locator(".sheet-place:not([hidden]) [data-testid=sheet]");
  const needs = top.getByRole("button", { name: /^Needs you/ });
  try {
    await expect(board.getByRole("heading", { name: "Needs you" })).toBeVisible();
    await expectAccessible(page, "on the empty board", undefined, [
      { name: "board" },
      {
        name: "Earlier",
        click: "[data-column=finished] .earlier",
        ready: "[data-sheet-key=earlier] [data-testid=sheet]",
      },
    ]);
    await page.keyboard.press("Escape");
    // A sheet takes the focus; Escape gives it back to what opened it.
    await top.getByTestId("open-code").click();
    await expect(sheet.getByRole("heading", { name: /^Code/ })).toBeFocused();
    await expectAccessible(page, "in Code", ".sheet-place:not([hidden])");
    await page.keyboard.press("Escape");
    await expect(top.getByTestId("open-code")).toBeFocused();

    await board.getByRole("button", { name: /^New task/ }).click();
    const field = page.getByRole("textbox", { name: "New task for the Coordinator" });
    await field.fill("Write the notes");
    await field.press("Enter");
    // Starting keeps the person in the (empty) field (ROUND-3 rule 4).
    await expect(page.getByText('Started "Write the notes"')).toBeVisible();
    await expect(field).toBeFocused();
    await expect(needs).toHaveText(/3/);

    // The Needs you list takes the focus and gives it back.
    await needs.press("Enter");
    const list = page.getByRole("dialog", { name: "Needs you" });
    await expect(list.getByRole("button", { name: /Write the notes/ }).first()).toBeFocused();
    await expectAccessible(page, "in the Needs you list", "[role=dialog]");
    await page.keyboard.press("Escape");
    await expect(needs).toBeFocused();

    // A card opens with Enter; the sheet's title has the focus.
    const card = board.locator("[data-card]").first();
    await card.focus();
    await card.press("Enter");
    await expect(sheet.getByRole("heading", { name: "Write the notes" })).toBeFocused();
    await page.emulateMedia({ colorScheme: "light" });
    await expectAccessible(page, "in a task's sheet with an approval, light");
    await page.emulateMedia({ colorScheme: "dark" });
    for (let left = 3; left > 0; left--) {
      await clickWhenArmed(page, sheet.getByRole("button", { name: /^Allow once/ }));
      await expect(sheet.getByText("Allowed once.")).toBeFocused();
      await sheet.getByTestId("needs-next").click();
    }

    // Next led on to a part's Review tab: arrows move along the tabs, Keep leaves the focus on its result.
    const tabs = sheet.getByRole("tablist", { name: "Task" });
    await expect(tabs.getByRole("tab", { name: "Review" })).toHaveAttribute("aria-selected", "true");
    await expectAccessible(page, "on a part's Review tab", ".sheet-place:not([hidden])");
    await tabs.getByRole("tab", { name: "Review" }).focus();
    await page.keyboard.press("ArrowLeft");
    await expect(tabs.getByRole("tab", { name: "Conversation" })).toBeFocused();
    await expect(tabs.getByRole("tab", { name: "Conversation" })).toHaveAttribute("aria-selected", "true");
    await page.keyboard.press("ArrowRight");
    await expect(tabs.getByRole("tab", { name: "Review" })).toHaveAttribute("aria-selected", "true");
    await clickWhenArmed(page, sheet.getByRole("button", { name: /^Keep changes/ }));
    await expect(sheet.getByText(/^Kept\./)).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(card).toBeFocused();
  } finally {
    await stopAgents(page);
  }
});
