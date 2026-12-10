import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type AxeStep, expect, expectAccessible, loadProject, test } from "../test";

// axe on the screens every session passes through, in each look a person can
// ask the system for. The task, review and side flows run it in
// a11y-list.spec.ts and in their own tests, where those screens are reached.
// One test, so the page starts once.
test("the start screen, an open file and the palette pass axe in every look; forced colors keep focus rings", async ({
  page,
}) => {
  await page.emulateMedia({ colorScheme: "dark" });
  await page.goto(process.env.OVRA_URL ?? "");
  const start = page.getByTestId("project-list");
  await expect(start.getByRole("button", { name: /^Choose folder…/ })).toBeVisible();
  // The project list is the page's main content until a project opens.
  await expect(page.getByRole("main")).toContainText("Choose folder");
  await expectAccessible(page, "on the start screen");
  await page.emulateMedia({ colorScheme: "light", contrast: "more" });
  await expectAccessible(page, "on the start screen, light, increased contrast");

  const dir = mkdtempSync(join(tmpdir(), "ovra-a11y-"));
  writeFileSync(join(dir, "README.md"), "# Notes\n\nSome text.\n");
  writeFileSync(join(dir, "main.rs"), 'fn main() {\n    println!("hi");\n}\n');
  await page.emulateMedia({ colorScheme: "light", contrast: "no-preference" });
  await loadProject(page, dir, undefined, { side: { tab: "files", width: "full" } });
  const code = page.getByTestId("side-over");
  await code.getByRole("treeitem", { name: /main\.rs/ }).dblclick();
  await expect(code.getByRole("tab", { name: "main.rs" })).toBeVisible();
  await expect(code.locator("#ovra-tabpanel")).toContainText("println");
  // The tab list holds only tabs; the pointer's pin and close buttons are not read out.
  await expect(code.getByRole("tablist", { name: "Open files" }).getByRole("button")).toHaveCount(0);
  await expectAccessible(page, "with a file open, light");
  await page.emulateMedia({ colorScheme: "dark", contrast: "more" });
  await expectAccessible(page, "with a file open, dark, increased contrast");
  await page.keyboard.press("Alt+P");
  await expect(page.getByRole("dialog", { name: "Command palette" })).toBeVisible();
  // Checked once the files are listed, not while the list is still empty.
  await expect(page.getByRole("option").first()).toBeVisible();
  await expectAccessible(page, "with the palette open");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("side")).toBeHidden();

  // Forced colors drop box-shadow and accent fills: a list row and the
  // Coordinator's field, which ring that way, show an outline instead.
  await page.emulateMedia({ forcedColors: "active" });
  const ring = (selector: string) =>
    page.evaluate((s) => {
      const style = getComputedStyle(document.querySelector(s) as Element);
      return style.outlineStyle !== "none" && Number.parseFloat(style.outlineWidth) >= 2;
    }, selector);
  const field = page.getByRole("textbox", { name: "Tell the Coordinator what to do" });
  await field.focus();
  await page.keyboard.press("Shift+Tab");
  await field.press("a");
  expect(await ring(".msg-field:has(textarea:focus-visible)")).toBe(true);
  await page
    .getByRole("navigation", { name: "Tasks" })
    .getByRole("button", { name: /^Coordinator/ })
    .focus();
  expect(await ring(":focus-visible")).toBe(true);
});

// Every Settings page, in one pass so the page and project start once: the
// five group pages, every page under them (Trust with a hook to review) and
// Schedules, which shows only while it is switched on.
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
  // evaluateAll does not wait: under load the dialog could still be empty.
  await expect(list.locator("[data-pane]").first()).toBeVisible();
  const groups = await list.locator("[data-pane]").evaluateAll((rows) => rows.map((row) => row.dataset.pane ?? ""));
  expect(groups).toEqual(["general", "access", "agents", "extras", "devices"]);
  // The group pages in one call into the page; each is opened as a click on its row would.
  await expectAccessible(
    page,
    "in Settings",
    "[data-testid=settings] .pane",
    groups.map((id) => ({
      name: id,
      click: `[data-testid=settings] [data-pane="${id}"]`,
      ready: `[data-testid=settings-${id}]`,
    })),
  );
  // The pages under them, from each group's own rows. Servers and Skills are
  // sheets over the window, Settings gives way to them; Schedules shows while it is on.
  await list.locator('[data-pane="extras"]').click();
  await settings.getByTestId("schedules-switch").check();
  try {
    const steps: AxeStep[] = [];
    for (const group of groups) {
      const pane = `[data-testid=settings] [data-pane="${group}"]`;
      await list.locator(`[data-pane="${group}"]`).click();
      await expect(settings.getByTestId(`settings-${group}`)).toBeVisible();
      // Each row and the page it opens; the activity log is a sheet of its own.
      const rows = await settings
        .locator(".pane :is([data-testid^=open-], [data-testid^=access-open-])")
        .evaluateAll((all) => all.map((row) => (row as HTMLElement).dataset.testid ?? ""));
      for (const row of rows) {
        const id = row.replace(/^(access-)?open-/, "");
        if (["servers", "skills", "log"].includes(id)) continue;
        steps.push(
          { name: group, click: pane, ready: `[data-testid=settings-${group}]`, check: false },
          {
            name: `${group} > ${id}`,
            click: `[data-testid=${row}]`,
            ready: `[data-testid=settings-${id}]${id === "trust" ? " .trust h3" : ""}`,
          },
        );
      }
    }
    expect(steps.map((step) => step.name).filter((name) => name.includes(">"))).toEqual(
      expect.arrayContaining(["access > trust", "access > keys", "extras > schedules", "devices > phone"]),
    );
    // Only the page itself: the window around it was checked above.
    await expectAccessible(page, "in Settings", "[data-testid=settings] .pane", steps);
  } finally {
    // The daemon is shared: other tests see Settings as they expect.
    await list.locator('[data-pane="extras"]').click();
    await settings.getByTestId("schedules-switch").uncheck();
  }
});
