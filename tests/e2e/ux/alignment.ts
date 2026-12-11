// Finds what sits off its line, screen by screen, and saves a screenshot of each:
//
//   just ux tests/e2e/ux/alignment.ts [--browser webkit]
//
// Three causes the owner's Mac screenshots showed (docs/ux-reviews/2026-11-26-alignment):
// - a button the browser styles (a component used a class its parent scopes),
// - an icon on a text line (an inline SVG sits on the baseline, high in its box),
// - text in a box shorter than its line (the line overflows and the text sits low).
// And a fourth from 2026-12-01: a title or Close/Hide button that scrolls away
// with the content under it (tests/e2e/pinned.ts).
// It also reports any icon whose middle is 1 px or more off its control's middle,
// and an icon-only button's icon off its middle across or wider than its room
// (tests/e2e/centred.ts).
// It walks the screens of overflow.ts (every menu, popover, the task, each side
// tab, the approval box, every Settings page) in dark and light.
// Findings go to <out>/findings.json, screenshots beside them. OVRA_UX_SIZES
// sets the window sizes (default 1280x800).

import { offCentreIcons } from "../centred.ts";
import { scrollingHeaders } from "../pinned.ts";
import { type Finding, report } from "./harsh-kit.ts";
import { type OnScreen, walkScreens } from "./overflow.ts";
import type { Session } from "./run.ts";

const SIZES = (process.env.OVRA_UX_SIZES ?? "1280x800").split(",").map((s) => {
  const [width, height] = s.split("x").map(Number);
  return { width: width ?? 0, height: height ?? 0 };
});

/** What sits off its line on the open screen. */
const offLine: OnScreen = async (page, screen) => {
  await page.evaluate(() => document.fonts.ready);
  const list: { kind: string; what: string; detail: string }[] = await page.evaluate(() => {
    const out: { kind: string; what: string; detail: string }[] = [];
    const shown = (el: Element): boolean => {
      const r = el.getBoundingClientRect();
      const cs = getComputedStyle(el);
      return r.width > 0 && r.height > 0 && cs.visibility !== "hidden" && cs.opacity !== "0";
    };
    const what = (el: Element): string => {
      const id = el.getAttribute("data-testid") ?? el.getAttribute("aria-label") ?? el.getAttribute("title");
      const text = (el.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, 40);
      const cls = [...el.classList].filter((c) => !c.startsWith("svelte-")).join(".");
      return `${el.tagName.toLowerCase()}${cls ? `.${cls}` : ""} ${id ? `[${id}]` : ""} ${text ? `"${text}"` : ""}`.trim();
    };
    const middle = (el: Element): number => {
      const r = el.getBoundingClientRect();
      return r.top + r.height / 2;
    };
    for (const b of document.querySelectorAll("button, select")) {
      if (!shown(b)) continue;
      const cs = getComputedStyle(b);
      if (cs.borderTopStyle === "outset" || cs.borderTopStyle === "inset")
        out.push({ kind: "browser-styled", what: what(b), detail: `border ${cs.borderTopStyle} ${cs.borderTopWidth}` });
    }
    for (const svg of document.querySelectorAll("svg")) {
      if (!shown(svg)) continue;
      const parent = svg.parentElement;
      if (!parent) continue;
      const display = getComputedStyle(svg).display;
      const parentDisplay = getComputedStyle(parent).display;
      if (display === "inline" && !/flex|grid/.test(parentDisplay)) {
        const off = middle(svg) - middle(parent);
        if (Math.abs(off) >= 1)
          out.push({ kind: "icon-on-baseline", what: what(parent), detail: `icon ${off.toFixed(1)} px off its box` });
      }
      const control = svg.closest("button, [role=button], [role=tab], [role=menuitem], [role=option], summary");
      if (control && control !== svg && shown(control) && control.getBoundingClientRect().height <= 48) {
        // Only icons that are alone on their row in the control; a stacked icon is meant to be off-middle.
        const off = middle(svg) - middle(control);
        const r = control.getBoundingClientRect();
        const s = svg.getBoundingClientRect();
        // An icon over its name (the side rail's tabs) is stacked, whichever layout puts it there.
        const walker = document.createTreeWalker(control, NodeFilter.SHOW_TEXT);
        let under = false;
        for (let t = walker.nextNode(); t && !under; t = walker.nextNode()) {
          if (!(t.textContent ?? "").trim() || t.parentElement?.closest("svg, .visually-hidden")) continue;
          const range = document.createRange();
          range.selectNodeContents(t);
          const box = range.getBoundingClientRect();
          under = box.height > 0 && box.top >= s.bottom - 1;
        }
        if (
          Math.abs(off) >= 1 &&
          s.height < r.height - 2 &&
          !under &&
          getComputedStyle(control).flexDirection !== "column"
        )
          out.push({ kind: "icon-off-middle", what: what(control), detail: `icon ${off.toFixed(1)} px off` });
      }
    }
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    const seen = new Set<Element>();
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      const el = n.parentElement;
      if (!el || seen.has(el) || !(n.textContent ?? "").trim()) continue;
      seen.add(el);
      if (!shown(el) || el.closest("svg, .cm-editor, .xterm, textarea, [aria-hidden=true] .visually-hidden")) continue;
      const cs = getComputedStyle(el);
      if (cs.position === "absolute" && cs.clipPath !== "none") continue;
      const line = Number.parseFloat(cs.lineHeight);
      const h = el.getBoundingClientRect().height;
      if (/inline/.test(cs.display) && !/inline-(flex|grid|block)/.test(cs.display)) continue;
      if (Number.isFinite(line) && h > 0 && h < line - 0.5 && cs.whiteSpace !== "pre")
        out.push({
          kind: "text-taller-than-box",
          what: what(el),
          detail: `line ${line} px in a ${h.toFixed(1)} px box`,
        });
    }
    return out;
  });
  for (const c of await page.evaluate(offCentreIcons, null))
    list.push({
      kind: "icon-off-centre",
      what: c.what,
      detail: `icon ${c.x} px across, ${c.y} px down${c.room ? `, ${c.room} px wider than its room` : ""}`,
    });
  for (const h of await page.evaluate(scrollingHeaders, null))
    list.push({ kind: "header-scrolls", what: h.header, detail: `scrolls with ${h.scroller}` });
  return list.map((f): Finding => ({ screen, check: f.kind, what: `${f.what}: ${f.detail}` }));
};

export default async function alignment(session: Session): Promise<void> {
  const { out, found } = await walkScreens(session, SIZES, offLine);
  report(session, out, found);
}
