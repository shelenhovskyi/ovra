import { expect, type Page } from "@playwright/test";
import { shortScrollEnds } from "./scroll-end";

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
    const end = last
      ? last.getBoundingClientRect().bottom -
        log.getBoundingClientRect().top +
        // A conversation that keeps its end (kit/end-box) counts scrollTop from its end.
        (log.style.flexDirection === "column-reverse"
          ? log.scrollTop + log.scrollHeight - log.clientHeight
          : log.scrollTop)
      : 0;
    const pad = Number.parseFloat(getComputedStyle(log).paddingBottom);
    return {
      body: body.scrollHeight - body.clientHeight,
      blank: log.scrollHeight > log.clientHeight ? Math.round(log.scrollHeight - end - pad) : 0,
    };
  });
  expect(found.body, "how far the body around the conversation scrolls").toBeLessThanOrEqual(1);
  expect(found.blank, "blank under the conversation's last entry").toBeLessThanOrEqual(8);
}

/**
 * The conversation scrolls right up to what sits under it (the reply box, a
 * question, a request): its text is cut at most `most` px above the first
 * thing the dock draws, never at a band of blank above the box (the owner's
 * Mac, 2026-12-07: a message sliced ~10 px over the field). The scroller is
 * the task's transcript, or the centre's body where the page itself scrolls.
 * The room after the last line is inside the scroller (its padding), so this
 * stays near 0 while `expectScrollEnds` sees the gap once scrolled to the end.
 */
export async function gapAboveDock(page: Page): Promise<number> {
  const gap = await page.evaluate(async () => {
    // A resize lays the field's pill layer out a frame later.
    for (let i = 0; i < 2; i++) await new Promise((r) => requestAnimationFrame(r));
    const body = document.querySelector<HTMLElement>("[data-testid=centre-body]");
    const dock = document.querySelector<HTMLElement>("[data-testid=centre-dock]");
    if (!body || !dock) return null;
    const log = body.querySelector<HTMLElement>("[data-testid=transcript]") ?? body;
    // Where the scrolled text is cut: the scroller's padding box (its text passes under its own padding).
    const clip = log.getBoundingClientRect().bottom - Number.parseFloat(getComputedStyle(log).borderBottomWidth);
    // The first thing the dock draws: a box with a fill or an edge, a control, or text of its own.
    const paints = (el: Element): boolean => {
      const s = getComputedStyle(el);
      const r = el.getBoundingClientRect();
      if (r.width < 2 || r.height < 2 || s.visibility === "hidden" || el.closest("[aria-hidden=true]")) return false;
      if (["TEXTAREA", "INPUT", "BUTTON", "IMG", "svg"].includes(el.tagName)) return true;
      if (Number.parseFloat(s.borderTopWidth) > 0 || !/rgba\(0, 0, 0, 0\)|transparent/.test(s.backgroundColor))
        return true;
      return [...el.childNodes].some((n) => n.nodeType === Node.TEXT_NODE && n.textContent?.trim());
    };
    const tops = [...dock.querySelectorAll("*")].filter(paints).map((el) => el.getBoundingClientRect().top);
    return tops.length ? Math.round((Math.min(...tops) - clip) * 10) / 10 : null;
  });
  if (gap === null) throw new Error("no conversation, or nothing drawn in the dock under it");
  // Below zero the dock covers the log's last lines.
  expect(gap, "the dock over the conversation").toBeGreaterThanOrEqual(-0.5);
  return gap;
}

/** Fails on a scroller on the page with too little room after its last item (scroll-end.ts). */
export async function expectScrollEnds(page: Page, where: string): Promise<void> {
  expect(await page.evaluate(shortScrollEnds), `scrollers without room at their end, ${where}`).toEqual([]);
}

/**
 * The conversation scrolls right up to the header's line: the scroller (the task's
 * transcript, or the centre's body) starts at it, never a strip of blank under it
 * that cut a message off below the line (the owner's Mac, 2026-12-09: ~12 px).
 * The room above the first line at rest is inside the scroller.
 */
export async function gapUnderHead(page: Page): Promise<number> {
  const gap = await page.evaluate(() => {
    const centre = document.querySelector<HTMLElement>("[data-testid=centre]");
    const body = centre?.querySelector<HTMLElement>("[data-testid=centre-body]");
    const head = body?.previousElementSibling;
    if (!body || !head) return null;
    const log = body.querySelector<HTMLElement>("[data-testid=transcript]") ?? body;
    return Math.round((log.getBoundingClientRect().top - head.getBoundingClientRect().bottom) * 10) / 10;
  });
  if (gap === null) throw new Error("no conversation under a header");
  return gap;
}
