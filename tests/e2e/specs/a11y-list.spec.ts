import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { clickWhenArmed, expect, expectAccessible, expectNoFrame, loadProject, stopAgents, test } from "../test";

// The new window (docs/specs/redesign-list.md, J4), along one Coordinator
// task with the fake agent whose three parts each ask once and then wait for
// review: axe on the Coordinator page, a task with an approval, the Mod+N box,
// the review dock and the side; the focus goes where the person went and back
// (Next, the box, Show changes, Half, Esc, Keep), never to the page itself.
/** A git project with a long folder name: the Auto yes names it and must stay in its box. */
function gitProject(): string {
  const dir = mkdtempSync(join(tmpdir(), "ovra-a11y-list-window-"));
  writeFileSync(join(dir, "README.md"), "teh readme\n");
  const git = (...args: string[]) => execFileSync("git", args, { cwd: dir });
  git("init", "-q", "-b", "main");
  git("config", "user.name", "e2e");
  git("config", "user.email", "e2e@example.invalid");
  git("add", ".");
  git("commit", "-q", "-m", "start");
  return dir;
}

/** Access for new tasks lives on the Coordinator's setup page, opened from More. */
async function access(page: Page): Promise<void> {
  await page.getByRole("main", { name: "Coordinator" }).getByTestId("coordinator-more").click();
  await page.getByRole("menuitem", { name: "Set up the Coordinator…" }).click();
  await page.getByTestId("setup-access").click();
}

async function back(page: Page): Promise<void> {
  const button = page.getByTestId("setup-back");
  if (await button.isVisible()) await button.click();
}

test("the Coordinator page and the access menu's Auto box pass axe", async ({ page }) => {
  await loadProject(page, gitProject());
  await expect(
    page.getByTestId("centre-place").getByRole("textbox", { name: "Tell the Coordinator what to do" }),
  ).toBeVisible();
  await expectAccessible(page, "on the Coordinator page");
  await access(page);
  // Auto asks again in a box of its own; its long yes stays inside the box and the menu.
  await page.getByRole("radio", { name: /^Auto/ }).click();
  await expect(page.getByTestId("access-confirm")).toBeVisible();
  await expectAccessible(page, "in the access menu's Auto box", "[data-testid=access-menu]");
  await page.getByTestId("access-risk").getByRole("button", { name: "Cancel" }).click();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog", { name: "Access" })).toBeHidden();
  await back(page);
});

test("the new window passes axe and keeps the focus along a task, the side and back", async ({ page }) => {
  const dir = gitProject();
  await page.clock.install();
  await loadProject(page, dir);
  const list = page.getByRole("navigation", { name: "Tasks" });
  const centre = page.getByTestId("centre-place");
  const field = centre.getByRole("textbox", { name: "Tell the Coordinator what to do" });
  // In a browser tab Mod+N and Mod+J belong to the browser: Alt stands in.
  const next = async () => {
    await page.clock.fastForward(600);
    await page.keyboard.press("Alt+J");
  };
  /** The level new tasks start with before this test, put back at its end. */
  let initial: string | null = null;
  try {
    await expect(field).toBeVisible();
    // Every part asks before its change, so the approval box shows in the centre.
    await access(page);
    initial = await page
      .locator("[data-testid=access-menu] [role=radio][aria-checked=true]")
      .getAttribute("data-level");
    await page.getByRole("radio", { name: /^Ask first/ }).click();
    await expect(page.getByRole("radio", { name: /^Ask first/ })).toBeChecked();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog", { name: "Access" })).toBeHidden();
    await back(page);

    await field.fill("Write the notes");
    await field.press("Enter");
    // Once the task waits, its approval row in the log names it a second time.
    await expect(
      centre.getByRole("log", { name: "Conversation with the Coordinator" }).getByTestId("coordinator-task").first(),
    ).toContainText("Write the notes");
    await expect(field).toBeFocused();
    await expect(page.getByTestId("needs-button")).toHaveText(/· 1$/);
    // At 200% zoom (640 px) the project's name and the Needs you count never lie under each other.
    await page.setViewportSize({ width: 640, height: 400 });
    // The narrow layout follows the resize a frame or two later: poll until it settles.
    await expect
      .poll(
        async () => {
          const name = await page.getByTestId("project-name").boundingBox();
          const needs = await page.getByTestId("needs-button").boundingBox();
          return !!name && !!needs && name.x + name.width <= needs.x && name.width >= 24;
        },
        { intervals: [25] },
      )
      .toBe(true);
    // With something waiting on the Coordinator page, its box stays inside the window: the page scrolls.
    const fieldAt = await field.boundingBox();
    expect((fieldAt?.y ?? 999) + (fieldAt?.height ?? 0)).toBeLessThanOrEqual(400);
    await page.setViewportSize({ width: 1280, height: 720 });
    // The task's line under the Coordinator's opens it: the focus lands on the task's title.
    await centre.getByRole("button", { name: "Write the notes", exact: true }).press("Enter");
    await expect(centre.getByRole("heading", { level: 2, name: "Write the notes" })).toBeFocused();
    // A place the focus is put by program (the title, the approval box) draws no frame (owner, 2026-12-11).
    await expectNoFrame(page, "on the task's title opened by Enter");

    // Next opens the waiting part in the centre (never beside its task) and focuses its approval box.
    await next();
    const parts = centre;
    const approval = parts.getByRole("group", { name: /^Approval/ });
    await expect(approval).toBeFocused();
    await expectNoFrame(page, "on the approval box Next focused");
    await expect(list.locator("[aria-current=page]")).toHaveCount(1);
    await page.emulateMedia({ colorScheme: "light" });
    await expectAccessible(page, "on a task with an approval, light");
    await page.emulateMedia({ colorScheme: "dark" });

    // The Mod+N box takes the focus and gives it back; the task stays.
    await page.keyboard.press("Alt+N");
    const box = page.getByRole("dialog", { name: "Tell the Coordinator" });
    await expect(box.getByRole("textbox")).toBeFocused();
    await expectAccessible(page, "in the Mod+N box", "[role=dialog]");
    await page.keyboard.press("Escape");
    await expect(approval).toBeFocused();

    // The conversation is a tab stop so the keys scroll it: it rings when Tab reaches it, and never when
    // the focus comes back to it by program after a key (Esc, Jump, the window coming back).
    const log = parts.getByTestId("transcript").first();
    await log.focus();
    await page.keyboard.press("Shift+Tab");
    await page.keyboard.press("Tab");
    await expect(log).toBeFocused();
    await expect(log).toHaveCSS("outline-style", "solid");
    // A key the page leaves alone, then a focus by program: the browser counts that as keyboard focus.
    await page.keyboard.press("Shift");
    await log.evaluate((el) => {
      (el as HTMLElement).blur();
      (el as HTMLElement).focus();
    });
    await expect(log).toHaveCSS("outline-style", "none");
    await expectNoFrame(page, "on the conversation focused by program");

    for (let left = 3; left > 0; left--) {
      await clickWhenArmed(page, parts.getByRole("button", { name: /^Allow once/ }));
      // No line says it (owner, 2026-12-08); the focus stays in the part's place, never on the page.
      await expect(parts.getByRole("button", { name: /^Allow once/ })).toHaveCount(0);
      await expect.poll(() => parts.evaluate((place) => place.contains(document.activeElement))).toBe(true);
      if (left > 1) await next();
    }

    // The last part's result: "Ready to look at" ends the conversation; Look opens the Look window, which
    // takes the focus and gives it back to Look when Esc closes it.
    const look = centre.getByTestId("ready-look");
    await expect(look).toBeVisible();
    await look.focus();
    await page.clock.fastForward(600);
    await page.keyboard.press("Enter");
    const lookWindow = page.getByTestId("look");
    await expect(lookWindow).toBeVisible();
    await expect.poll(() => lookWindow.evaluate((w) => w.contains(document.activeElement))).toBe(true);
    await expectAccessible(page, "in the Look window", "[data-testid=look]");
    await page.keyboard.press("Escape");
    await expect(lookWindow).toBeHidden();
    await expect(look).toBeFocused();
    // The rail's Changes open the side on them.
    await page.getByTestId("side-tab-changes").focus();
    await page.keyboard.press("Enter");
    const side = page.getByRole("complementary", { name: "What this task touches" });
    await expect(page.getByTestId("side-tab-changes")).toBeFocused();
    await expectAccessible(page, "with the side open on a task's changes");
    // Arrows only move along the rail (round 12, KEY-2: each arrow opened its tab, Terminal took the keys).
    await page.keyboard.press("ArrowDown");
    await expect(page.getByTestId("side-tab-changes")).toHaveAttribute("aria-selected", "true");
    await page.keyboard.press("ArrowUp");
    await expect(page.getByTestId("side-tab-changes")).toBeFocused();

    // Expanded, the side lies over the window: the focus goes with it, nothing under it is reached; Esc steps back.
    await page.keyboard.press("ControlOrMeta+Shift+Enter");
    const over = page.getByTestId("side-over");
    await expect(over.getByRole("button", { name: "Hide the side" })).toBeFocused();
    await expect(page.locator(".centre-main")).toHaveAttribute("inert", "");
    await page.keyboard.press("Escape");
    await expect(side.getByRole("button", { name: "Hide the side" })).toBeFocused();
    await page.keyboard.press("Escape");
    // The focus stays in the window, never on the page.
    await expect(side).toBeHidden();
    await expect.poll(() => page.evaluate(() => document.activeElement !== document.body)).toBe(true);

    // Next to a part's review lands on Look, where its parts are kept together, not on the task's row.
    await next();
    await expect(look).toBeFocused();

    // Forced colours drop fills: the open row keeps a line of its own.
    await page.emulateMedia({ forcedColors: "active" });
    expect(
      await list
        .locator("[aria-current=page]")
        .evaluate(
          (row) => getComputedStyle(row).outlineStyle !== "none" || getComputedStyle(row).borderStyle !== "none",
        ),
    ).toBe(true);
    await page.emulateMedia({ forcedColors: "none" });
  } finally {
    await stopAgents(page);
    // The daemon is shared: later tests start tasks at the default level.
    if (
      initial &&
      (await page.getByRole("main", { name: "Coordinator" }).getByTestId("coordinator-more").isVisible())
    ) {
      await access(page);
      await page.getByTestId(`access-level-${initial}`).click();
      if (await page.getByTestId("access-confirm").isVisible()) await page.getByTestId("access-confirm").click();
      await page.keyboard.press("Escape");
      await back(page);
    }
  }
});
