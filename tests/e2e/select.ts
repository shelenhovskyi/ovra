import { expect, type Locator, type Page } from "@playwright/test";

/**
 * Select all in a conversation takes every line it shows: the agent's words and
 * the step lines between them (a burst, a step, "N steps before"), which once
 * stayed out as chrome and left gaps in a drag (owner's Mac, 2026-12-08). Only
 * the conversation: nothing of the window around it.
 */
export async function expectSelectsAll(page: Page, log: Locator, { steps = true } = {}): Promise<void> {
  await log.focus();
  await page.keyboard.press("ControlOrMeta+KeyA");
  const found = await log.evaluate((el) => {
    const picked = document.getSelection()?.toString() ?? "";
    // Compared without spaces: a line's parts (its words, its +1 −0) sit apart by layout, not by text.
    const flat = picked.replace(/\s+/g, "");
    const lines = [...el.querySelectorAll<HTMLElement>("summary")]
      .filter((s) => s.checkVisibility())
      .map((s) => (s.textContent ?? "").replace(/\s+/g, ""))
      .filter((line) => line !== "");
    const range = document.getSelection()?.rangeCount ? document.getSelection()?.getRangeAt(0) : null;
    return {
      picked,
      missing: lines.filter((line) => !flat.includes(line)),
      lines: lines.length,
      within: !!range && el.contains(range.commonAncestorContainer),
    };
  });
  if (steps) expect(found.lines, "step lines on screen").toBeGreaterThan(0);
  expect(found.missing, "step lines left out of the selection").toEqual([]);
  expect(found.picked.trim(), "selected words").not.toBe("");
  expect(found.within, "the selection stays in the conversation").toBe(true);
  await page.evaluate(() => document.getSelection()?.removeAllRanges());
}
