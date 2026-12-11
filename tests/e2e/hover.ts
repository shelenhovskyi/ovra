// Clickable things that do not answer the pointer. The owner's Mac build
// (2026-12-08): task rows under an open "N done" fold changed only the cursor,
// with no fill under it, and the task's Stop button kept the arrow. Every
// clickable thing (button, link, row, tab, menu item, chip, summary) shows the
// hand and looks different under the pointer.
//
// `hoverTargets` runs in the page: it marks every shown, enabled clickable
// thing that the pointer can reach (not covered, not scrolled away) with
// data-hover-probe and returns where to point at it. `silentOnHover` points at
// each one and compares a picture of its box with the pointer away and on it;
// a box whose pixels barely move is silent, a hit whose cursor is not the hand
// is listed too. Pixels, not styles: a fill in the colour of the ground, or a
// rule on an element that is not drawn, reads as silent, as it looks.
//
// Nothing moves under the pointer either (owner, 2026-12-11: an answer's
// bubble grew a Change button on hover and the conversation jumped). Each
// clickable thing, and each element a `:hover` rule of the page's styles
// answers (a row, a bubble, a card), is pointed at with the layout of every
// element noted before and after: one whose box (offsets, not transforms)
// moved or changed size is a shift. A hover shows a fill, a colour or a thing
// in room already kept for it, laid over the rest; it never makes room.
// `scripts/check_hover_steady.py` (in `just check`) catches the same in the
// styles before they run.
// Not in the required e2e: `just ux tests/e2e/ux/hover.ts`.

import type { Page } from "@playwright/test";

/** One clickable thing the pointer can reach. */
type Target = {
  probe: number;
  what: string;
  x: number;
  y: number;
  clip: { x: number; y: number; width: number; height: number };
};

/** One clickable thing that does not answer the pointer, or anything that moves the layout under it. */
export type Silent = { what: string; why: "no-change" | "cursor" | "shift"; cursor?: string; moved?: string };

/** One element a `:hover` rule answers that is not clickable: only the layout is checked under it. */
type Anchor = { probe: number; what: string; x: number; y: number };

/** Clickable things the pointer can reach, in `within` when given. */
function hoverTargets(within: string | null = null): Target[] {
  const CLICKABLE =
    "button, a[href], summary, select, label:has(> input[type=checkbox], > input[type=radio]), [role=button], [role=link], [role=tab], [role=menuitem], [role=menuitemcheckbox], [role=menuitemradio], [role=option], [role=treeitem], [role=switch], [role=checkbox], [role=radio]";
  // Text and code surfaces: their own clicks (a caret, a fold) are not controls.
  const skip = ".cm-editor, .xterm, iframe, canvas, [role=tooltip]";
  const label = (el: Element): string => {
    const id = el.getAttribute("data-testid") ?? el.getAttribute("aria-label");
    const text = (el.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, 32);
    const cls = [...el.classList].filter((c) => !c.startsWith("svelte-")).join(".");
    return `${el.tagName.toLowerCase()}${cls ? `.${cls}` : ""}${id ? ` [${id}]` : ""}${text ? ` "${text}"` : ""}`;
  };
  const root = within ? document.querySelector(within) : document;
  if (!root) return [];
  for (const el of document.querySelectorAll("[data-hover-probe]")) el.removeAttribute("data-hover-probe");
  const found: Target[] = [];
  let probe = 0;
  for (const el of root.querySelectorAll<HTMLElement>(CLICKABLE)) {
    if (el.closest(skip) || el.closest("[inert], [hidden], [aria-hidden=true]")) continue;
    if (el.matches(":disabled, [aria-disabled=true]")) continue;
    // What is open or chosen already stays as it is under the pointer: the open
    // row, the chosen tab, option or segment, the button whose menu is open, the
    // item the keyboard is on.
    if (
      el.matches(
        "[aria-current]:not([aria-current=false]), [aria-selected=true], [role=radio][aria-checked=true], [role=menuitemradio][aria-checked=true], .seg > [aria-pressed=true], [aria-haspopup][aria-expanded=true], [aria-controls][aria-expanded=true]",
      ) ||
      el === document.activeElement
    )
      continue;
    if (!el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
    const r = el.getBoundingClientRect();
    if (r.width < 6 || r.height < 6) continue;
    const left = Math.max(r.left, 0);
    const top = Math.max(r.top, 0);
    const right = Math.min(r.right, innerWidth);
    const bottom = Math.min(r.bottom, innerHeight);
    if (right - left < 6 || bottom - top < 6) continue;
    // The middle, then near the start (a row whose middle holds a button of its own).
    const points = [
      [(left + right) / 2, (top + bottom) / 2],
      [left + Math.min(8, (right - left) / 4), (top + bottom) / 2],
    ] as const;
    const at = points.find(([x, y]) => {
      const hit = document.elementFromPoint(x, y);
      return !!hit && hit.closest(CLICKABLE) === el;
    });
    if (!at) continue;
    el.setAttribute("data-hover-probe", String(probe));
    found.push({
      probe,
      what: label(el),
      x: at[0],
      y: at[1],
      clip: { x: left, y: top, width: right - left, height: bottom - top },
    });
    probe += 1;
  }
  return found;
}

/**
 * Elements, not clickable, that a `:hover` rule of the page's styles answers
 * and the pointer can reach: the compound that carries `:hover` (or
 * `:not(:hover)`), without it, and what comes before it, names them. Marked
 * with data-hover-anchor.
 */
function hoverAnchors(within: string | null = null): Anchor[] {
  const CLICKABLE =
    "button, a[href], summary, select, label, input, textarea, [contenteditable], [role=button], [role=link], [role=tab], [role=menuitem], [role=menuitemcheckbox], [role=menuitemradio], [role=option], [role=treeitem], [role=switch], [role=checkbox], [role=radio]";
  const skip = ".cm-editor, .xterm, iframe, canvas, [role=tooltip]";
  const selectors = new Set<string>();
  const walk = (rules: CSSRuleList): void => {
    for (const rule of rules) {
      if (rule instanceof CSSStyleRule && rule.selectorText.includes(":hover")) {
        for (const one of rule.selectorText.split(/,(?![^(]*\))/)) {
          // Up to the end of the compound with :hover in it.
          const at = one.indexOf(":hover");
          if (at < 0) continue;
          const rest = one.slice(at);
          const end = rest.search(/[\s>+~](?![^(]*\))/);
          const upTo = (end < 0 ? one : one.slice(0, at + end))
            .replace(/:not\(:hover[^)]*\)/g, "")
            .replace(/:hover/g, "")
            .replace(/:has\(\s*\)/g, "")
            .trim();
          if (upTo) selectors.add(upTo);
        }
      }
      if ("cssRules" in rule && (rule as CSSGroupingRule).cssRules) walk((rule as CSSGroupingRule).cssRules);
    }
  };
  for (const sheet of document.styleSheets) {
    try {
      walk(sheet.cssRules);
    } catch {
      // A sheet from elsewhere: its rules cannot be read.
    }
  }
  const root = within ? document.querySelector(within) : document;
  if (!root) return [];
  for (const el of document.querySelectorAll("[data-hover-anchor]")) el.removeAttribute("data-hover-anchor");
  const els = new Set<HTMLElement>();
  for (const sel of selectors) {
    try {
      for (const el of root.querySelectorAll<HTMLElement>(sel)) els.add(el);
    } catch {
      // A selector the browser reads only inside its rule.
    }
  }
  const label = (el: Element): string => {
    const id = el.getAttribute("data-testid") ?? el.getAttribute("aria-label");
    const text = (el.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, 32);
    const cls = [...el.classList].filter((c) => !c.startsWith("svelte-")).join(".");
    return `${el.tagName.toLowerCase()}${cls ? `.${cls}` : ""}${id ? ` [${id}]` : ""}${text ? ` "${text}"` : ""}`;
  };
  const found: Anchor[] = [];
  let probe = 0;
  for (const el of els) {
    if (el === document.documentElement || el === document.body) continue;
    if (el.matches(CLICKABLE) || el.closest(skip) || el.closest("[inert], [hidden], [aria-hidden=true]")) continue;
    if (!el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
    const r = el.getBoundingClientRect();
    const left = Math.max(r.left, 0);
    const top = Math.max(r.top, 0);
    const right = Math.min(r.right, innerWidth);
    const bottom = Math.min(r.bottom, innerHeight);
    if (right - left < 6 || bottom - top < 6) continue;
    // A point on the element itself or on something in it that is not a control of its own.
    const points = [
      [left + 3, top + 3],
      [(left + right) / 2, (top + bottom) / 2],
      [right - 3, bottom - 3],
    ] as const;
    const at = points.find(([x, y]) => {
      const hit = document.elementFromPoint(x, y);
      return !!hit && el.contains(hit) && !(hit.closest(CLICKABLE) && el.contains(hit.closest(CLICKABLE)));
    });
    if (!at) continue;
    el.setAttribute("data-hover-anchor", String(probe));
    found.push({ probe, what: label(el), x: at[0], y: at[1] });
    probe += 1;
  }
  return found;
}

/** Notes the layout box (offsets, so a transform does not count) of every laid-out element. */
function noteLayout(): void {
  const boxes = new Map<HTMLElement, string>();
  for (const el of document.querySelectorAll<HTMLElement>("body *")) {
    if (el.offsetParent === null && getComputedStyle(el).position !== "fixed") continue;
    boxes.set(el, `${el.offsetLeft},${el.offsetTop},${el.offsetWidth},${el.offsetHeight}`);
  }
  (window as unknown as { __hoverLayout: Map<HTMLElement, string> }).__hoverLayout = boxes;
}

/** The first element noted by `noteLayout` whose box is not where it was, as a label, or null. */
function movedSince(): string | null {
  const boxes = (window as unknown as { __hoverLayout?: Map<HTMLElement, string> }).__hoverLayout;
  if (!boxes) return null;
  for (const [el, box] of boxes) {
    if (!el.isConnected) continue;
    const now =
      el.offsetParent === null && getComputedStyle(el).position !== "fixed"
        ? "gone"
        : `${el.offsetLeft},${el.offsetTop},${el.offsetWidth},${el.offsetHeight}`;
    if (now !== box) {
      const cls = [...el.classList].filter((c) => !c.startsWith("svelte-")).join(".");
      const text = (el.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, 24);
      return `${el.tagName.toLowerCase()}${cls ? `.${cls}` : ""}${text ? ` "${text}"` : ""} ${box} -> ${now}`;
    }
  }
  return null;
}

/** Share of pixels that differ visibly (some channel by 10 or more) between two PNGs of one size. */
async function changed(args: { a: string; b: string }): Promise<{ share: number; count: number }> {
  const pixels = async (b64: string): Promise<ImageData> => {
    const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
    const bitmap = await createImageBitmap(new Blob([bytes], { type: "image/png" }));
    const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
    const g = canvas.getContext("2d");
    if (!g) throw new Error("no 2d context");
    g.drawImage(bitmap, 0, 0);
    return g.getImageData(0, 0, bitmap.width, bitmap.height);
  };
  const [a, b] = [await pixels(args.a), await pixels(args.b)];
  if (a.width !== b.width || a.height !== b.height) return { share: 1, count: a.width * a.height };
  let count = 0;
  for (let i = 0; i < a.data.length; i += 4) {
    const d = Math.max(
      Math.abs((a.data[i] ?? 0) - (b.data[i] ?? 0)),
      Math.abs((a.data[i + 1] ?? 0) - (b.data[i + 1] ?? 0)),
      Math.abs((a.data[i + 2] ?? 0) - (b.data[i + 2] ?? 0)),
    );
    if (d >= 10) count += 1;
  }
  return { share: count / (a.width * a.height), count };
}

/** The cursor of what is under the point. */
function cursorAt(p: { x: number; y: number }): string {
  const hit = document.elementFromPoint(p.x, p.y);
  return hit ? getComputedStyle(hit).cursor : "";
}

// No transitions or running animations while measuring: the picture is taken
// at once, and a spinner must not read as a hover.
const STILL =
  "*, *::before, *::after { transition: none !important; animation-play-state: paused !important; caret-color: transparent !important; }";

/**
 * Points at every clickable thing on the page and lists the ones that do not
 * change under the pointer or keep the arrow. `seen` (labels) skips what an
 * earlier screen measured; `away` is a point that is none of them.
 */
export async function silentOnHover(
  page: Page,
  options: { seen?: Set<string>; away?: { x: number; y: number }; within?: string } = {},
): Promise<Silent[]> {
  const seen = options.seen ?? new Set<string>();
  const away = options.away ?? { x: 1, y: 1 };
  const still = await page.addStyleTag({ content: STILL });
  const found: Silent[] = [];
  try {
    await page.mouse.move(away.x, away.y);
    const targets = await page.evaluate(hoverTargets, options.within ?? null);
    const anchors = await page.evaluate(hoverAnchors, options.within ?? null);
    for (const t of targets) {
      if (seen.has(t.what)) continue;
      seen.add(t.what);
      await page.mouse.move(away.x, away.y);
      await page.evaluate(noteLayout);
      const clip = {
        x: Math.floor(t.clip.x),
        y: Math.floor(t.clip.y),
        width: Math.ceil(t.clip.width),
        height: Math.ceil(t.clip.height),
      };
      const before = (await page.screenshot({ clip, animations: "disabled", caret: "hide" })).toString("base64");
      await page.mouse.move(t.x, t.y);
      // The page moved (a menu closed, a row slid): what was measured is gone.
      const there = await page.evaluate(
        ({ probe, x, y }) => {
          const hit = document.elementFromPoint(x, y);
          const el = document.querySelector(`[data-hover-probe="${probe}"]`);
          return !!el && !!hit && el.contains(hit);
        },
        { probe: t.probe, x: t.x, y: t.y },
      );
      if (!there) continue;
      const moved = await page.evaluate(movedSince);
      if (moved) found.push({ what: t.what, why: "shift", moved });
      const after = (await page.screenshot({ clip, animations: "disabled", caret: "hide" })).toString("base64");
      const diff = await page.evaluate(changed, { a: before, b: after });
      // A hover fill or a text colour moves many pixels; an underline at least a line of them.
      const shows = diff.share >= 0.02 || diff.count >= Math.max(12, clip.width / 2);
      if (!shows) found.push({ what: t.what, why: "no-change" });
      const cursor = await page.evaluate(cursorAt, { x: t.x, y: t.y });
      if (cursor !== "pointer") found.push({ what: t.what, why: "cursor", cursor });
    }
    // What a `:hover` rule answers that is not a control: only the layout under it.
    for (const a of anchors) {
      if (seen.has(a.what)) continue;
      seen.add(a.what);
      await page.mouse.move(away.x, away.y);
      await page.evaluate(noteLayout);
      await page.mouse.move(a.x, a.y);
      const there = await page.evaluate(
        ({ probe, x, y }) => {
          const hit = document.elementFromPoint(x, y);
          const el = document.querySelector(`[data-hover-anchor="${probe}"]`);
          return !!el && !!hit && el.contains(hit);
        },
        { probe: a.probe, x: a.x, y: a.y },
      );
      if (!there) continue;
      const moved = await page.evaluate(movedSince);
      if (moved) found.push({ what: a.what, why: "shift", moved });
    }
  } finally {
    await page.mouse.move(away.x, away.y);
    await still.evaluate((el) => el.remove());
  }
  return found;
}
