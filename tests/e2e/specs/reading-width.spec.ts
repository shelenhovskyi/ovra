import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, loadProject, stopAgents, test } from "../test";

// The new window's centre keeps a task's conversation to one reading column
// (docs/design/tokens.md, "Reading width"): the title, the text and the dock
// start and end on one line, a wide block keeps inside the column (plain text
// wraps, code wraps on Show all), and a wide table wraps inside it. A code
// block's Copy button copies it whole.
/** What the clipboard holds. WebKit lets a page read it only on a paste, so there a scratch box takes one. */
async function clipboardText(page: Page, browserName: string): Promise<string> {
  if (browserName !== "webkit") return page.evaluate(() => navigator.clipboard.readText());
  const box = await page.evaluateHandle(() => {
    const box = document.createElement("textarea");
    document.body.append(box);
    box.focus();
    return box;
  });
  await page.keyboard.press("ControlOrMeta+V");
  const text = await box.evaluate((box) => {
    box.remove();
    return box.value;
  });
  await box.dispose();
  return text;
}

test("a task's conversation keeps to the reading column; wide blocks wrap inside it", { tag: "@look" }, async ({
  page,
  browserName,
}) => {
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
    await expect(centre.locator(".md > .md-code > pre").first()).toBeVisible();
    const at = await centre.evaluate((el) => {
      const rect = (s: string) => {
        const r = (el.querySelector(s) as HTMLElement).getBoundingClientRect();
        return { left: Math.round(r.left), right: Math.round(r.right) };
      };
      return {
        title: rect(".head .col .rows"),
        // The column, as the title holds it: prose inside it stops near 70 characters.
        text: rect(".head .col .rows"),
        prose: rect(".md > p"),
        dock: rect(".dock .col > *"),
        code: rect(".md > .md-code > pre"),
        table: rect(".md > .md-table"),
      };
    });
    const root = await page.evaluate(() => {
      const css = getComputedStyle(document.documentElement);
      return {
        read: Number.parseFloat(css.getPropertyValue("--read-w")),
      };
    });
    expect(at.text.right - at.text.left).toBe(root.read);
    // Prose lines stop near 70 characters, from the column's start.
    expect(at.prose.left).toBe(at.text.left);
    expect(at.prose.right).toBeLessThanOrEqual(at.text.right);
    expect(at.title).toEqual(at.text);
    expect(at.dock).toEqual(at.text);
    // The blocks' lines are longer than the column: they keep to the column
    // all the same (owner, 2026-12-06) and never scroll sideways (owner,
    // 2026-12-07). Plain text wraps; code keeps its lines until Show all.
    expect({ left: at.code.left, right: at.code.right }).toEqual(at.text);
    const wide = (pre: HTMLElement) => pre.scrollWidth > pre.clientWidth;
    const [text, code] = [centre.locator(".md > .md-code").nth(0), centre.locator(".md > .md-code").nth(1)];
    expect(await text.locator("pre").evaluate(wide)).toBe(false);
    await expect(text.getByRole("button", { name: "Show all" })).toBeHidden();
    expect(await code.locator("pre").evaluate(wide)).toBe(true);
    await code.getByRole("button", { name: "Show all" }).click();
    await expect(code.getByRole("button", { name: "Show less" })).toBeVisible();
    expect(await code.locator("pre").evaluate(wide)).toBe(false);
    // A table never leaves the text's column: its cells wrap instead.
    expect(at.table).toEqual(at.text);

    // Copy sits in the code block's corner, shows while the pointer is over
    // the block, and copies all of it, the lines past the edge too.
    // WebKit lets the page use the clipboard without asking; it knows no such permissions.
    if (browserName === "chromium") await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
    const block = centre.locator(".md > .md-code").first();
    const copy = block.getByRole("button", { name: "Copy" });
    await expect(copy).toHaveCSS("opacity", "0");
    await block.hover();
    await expect(copy).toHaveCSS("opacity", "1");
    await copy.click();
    await expect(block.getByRole("button", { name: "Copied" })).toBeVisible();
    const whole = await block.locator("pre").evaluate((pre) => (pre.textContent ?? "").replace(/\n$/, ""));
    expect(await clipboardText(page, browserName)).toBe(whole);

    // Inline code shows on every surface it sits on: the text, a table's
    // rows and its header (the tint is the text's colour, not a surface's).
    for (const scheme of ["dark", "light"] as const) {
      await page.emulateMedia({ colorScheme: scheme });
      // The window fades between schemes (shell/scheme-fade.ts): measure once it has settled.
      await expect(page.locator("html")).not.toHaveAttribute("data-scheme-fade");
      const ratios = await centre.evaluate((el) => {
        const rgba = (c: string) => {
          const v = (c.match(/[\d.]+/g) ?? []).map(Number);
          // "color(srgb r g b / a)" is 0..1, "rgb(r, g, b)" is 0..255.
          const k = c.startsWith("color(") ? 255 : 1;
          return { r: v[0] * k, g: v[1] * k, b: v[2] * k, a: v[3] ?? 1 };
        };
        const lum = (c: { r: number; g: number; b: number }) => {
          const ch = (x: number) => {
            const v = x / 255;
            return v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
          };
          return 0.2126 * ch(c.r) + 0.7152 * ch(c.g) + 0.0722 * ch(c.b);
        };
        const codes = [...el.querySelectorAll<HTMLElement>(".md p code, .md th code, .md td code")];
        return codes.map((code) => {
          // The first opaque surface under the code: its cell, its row, the table, the page.
          let under = code.parentElement ?? code;
          while (rgba(getComputedStyle(under).backgroundColor).a < 1 && under.parentElement)
            under = under.parentElement;
          const s = rgba(getComputedStyle(under).backgroundColor);
          const c = rgba(getComputedStyle(code).backgroundColor);
          const mix = {
            r: c.r * c.a + s.r * (1 - c.a),
            g: c.g * c.a + s.g * (1 - c.a),
            b: c.b * c.a + s.b * (1 - c.a),
          };
          const [hi, lo] = [lum(mix), lum(s)].sort((a, b) => b - a);
          return { in: code.parentElement?.tagName, ratio: (hi + 0.05) / (lo + 0.05) };
        });
      });
      expect(new Set(ratios.map((r) => r.in))).toEqual(new Set(["P", "TH", "TD"]));
      for (const r of ratios) expect(r.ratio, `${scheme} ${r.in}`).toBeGreaterThan(1.2);
    }
    await page.emulateMedia({ colorScheme: null });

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
          .locator(".head .col .rows")
          .first()
          .evaluate((p) => Math.round(p.getBoundingClientRect().width)),
      )
      .toBe(root.read);
  } finally {
    await stopAgents(page);
  }
});
