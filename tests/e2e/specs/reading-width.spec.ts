import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, loadProject, stopAgents, test } from "../test";

// The new window's centre keeps a task's conversation to one reading column
// (docs/design/tokens.md, "Reading width"): the title, the text and the dock
// start and end on one line, a wide code block grows to the right only, and a
// wide table wraps inside the column.
test("a task's conversation keeps to the reading column; wide code grows to the right", async ({ page }) => {
  const dir = mkdtempSync(join(tmpdir(), "ovra-reading-"));
  writeFileSync(join(dir, "README.md"), "teh readme\n");
  const git = (...args: string[]) => execFileSync("git", args, { cwd: dir });
  git("init", "-q", "-b", "main");
  git("config", "user.name", "e2e");
  git("config", "user.email", "e2e@example.invalid");
  git("add", ".");
  git("commit", "-q", "-m", "start");
  await page.setViewportSize({ width: 1440, height: 900 });
  await loadProject(page, dir);
  try {
    const box = page.getByRole("textbox", { name: "Tell the Coordinator what to do" });
    await box.fill("Harsh layout check");
    await box.press("Enter");
    await page.locator("[data-row]", { hasText: "Harsh layout check" }).first().click();
    const centre = page.getByTestId("centre");
    await expect(centre.locator(".md > pre").first()).toBeVisible();
    const at = await centre.evaluate((el) => {
      const rect = (s: string) => {
        const r = (el.querySelector(s) as HTMLElement).getBoundingClientRect();
        return { left: Math.round(r.left), right: Math.round(r.right) };
      };
      return {
        title: rect(".head .col .r1"),
        text: rect(".md > p"),
        dock: rect(".dock .col > *"),
        code: rect(".md > pre"),
        table: rect(".md > .md-table"),
        frame: rect(":scope > .scroll"),
      };
    });
    const root = await page.evaluate(() => {
      const css = getComputedStyle(document.documentElement);
      return {
        read: Number.parseFloat(css.getPropertyValue("--read-w")),
        wide: Number.parseFloat(css.getPropertyValue("--read-w-wide")),
      };
    });
    expect(at.text.right - at.text.left).toBe(root.read);
    expect(at.title).toEqual(at.text);
    expect(at.dock).toEqual(at.text);
    // The code block's lines are longer than the column: it starts with the
    // text, ends past it, never past --read-w-wide or the frame's padding.
    expect(at.code.left).toBe(at.text.left);
    expect(at.code.right).toBeGreaterThan(at.text.right);
    expect(at.code.right - at.code.left).toBeLessThanOrEqual(root.wide);
    expect(at.code.right).toBeLessThan(at.frame.right);
    // A table never leaves the text's column: its cells wrap instead.
    expect(at.table).toEqual(at.text);

    // A wide window keeps the whole reading width with the side open too.
    await page.setViewportSize({ width: 1920, height: 1080 });
    await page.keyboard.press("Escape");
    await centre
      .getByRole("button", { name: /^(Changes|Activity)/ })
      .first()
      .click();
    await expect(page.getByTestId("side")).toBeVisible();
    await expect
      .poll(() =>
        centre
          .locator(".md > p")
          .first()
          .evaluate((p) => Math.round(p.getBoundingClientRect().width)),
      )
      .toBe(root.read);
  } finally {
    await stopAgents(page);
  }
});
