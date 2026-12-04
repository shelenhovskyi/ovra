import { expect, type Page } from "@playwright/test";

/**
 * A task's conversation scrolls in one place: its transcript. The centre's
 * body around it never scrolls too (two scroll bars, the owner's Mac build of
 * 2026-12-04), and nothing but the log's own padding follows its last entry
 * (hidden labels placed outside the log once left a window of blank to scroll).
 */
export async function expectOneScroll(page: Page): Promise<void> {
  const found = await page.evaluate(() => {
    const body = document.querySelector<HTMLElement>("[data-testid=centre-body]");
    const log = body?.querySelector<HTMLElement>("[data-testid=transcript]");
    if (!body || !log) return { body: -1, blank: -1 };
    const last = [...log.querySelectorAll<HTMLElement>(".entries > *, .entries ~ *")].at(-1);
    const end = last ? last.getBoundingClientRect().bottom - log.getBoundingClientRect().top + log.scrollTop : 0;
    const pad = Number.parseFloat(getComputedStyle(log).paddingBottom);
    return {
      body: body.scrollHeight - body.clientHeight,
      blank: log.scrollHeight > log.clientHeight ? Math.round(log.scrollHeight - end - pad) : 0,
    };
  });
  expect(found.body, "how far the body around the conversation scrolls").toBeLessThanOrEqual(1);
  expect(found.blank, "blank under the conversation's last entry").toBeLessThanOrEqual(8);
}
