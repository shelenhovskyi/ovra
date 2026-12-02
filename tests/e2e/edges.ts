// Content stuck to the edge of its island. Text in a panel, card or dialog
// starts --pad-panel (16 px) from the island's edge; a row or field pill may
// start --sp-1 from it, with its own padding before its text
// (docs/design/tokens.md). The owner's Mac build kept showing panels whose
// text and banners touched the side panel's edge (2026-12-02, "the eternal
// spacing problem"). `contentAtEdge` runs in the page: it lists text closer
// than 12 px (--sp-3) to its island's left or right edge, and a filled box
// (a banner, a field, a button) closer than 4 px (--sp-1). Code, terminals,
// diffs and other full-bleed documents have their own gutters and are left out.

/** The islands whose content keeps --pad-panel from their edge. */
export const PADDED =
  ".list.island, [data-testid=centre], aside[data-testid=side], [data-testid=side-over], [data-testid=settings], .popover, [role=menu]";

/** One piece of content too close to its island's edge. */
export type AtEdge = { what: string; island: string; gap: number };

/** With `within`, only the islands in it or holding it are measured. */
export function contentAtEdge(islandSelector: string, within: string | null = null): AtEdge[] {
  const TEXT_MIN = 12;
  const BOX_MIN = 4;
  const bleed = ".cm-editor, .xterm, pre, table, iframe, canvas, img, [data-bleed], [role=separator]";
  const label = (el: Element): string => {
    const id = el.getAttribute("data-testid") ?? el.getAttribute("aria-label");
    const text = (el.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, 40);
    const cls = [...el.classList].filter((c) => !c.startsWith("svelte-")).join(".");
    return `${el.tagName.toLowerCase()}${cls ? `.${cls}` : ""}${id ? ` [${id}]` : ""}${text ? ` "${text}"` : ""}`;
  };
  const clear = (colour: string): boolean =>
    colour === "transparent" || /rgba\(.*,\s*0\)$/.test(colour) || /\/\s*0\)$/.test(colour);
  const filled = (cs: CSSStyleDeclaration): boolean =>
    !clear(cs.backgroundColor) || (cs.borderLeftStyle !== "none" && Number.parseFloat(cs.borderLeftWidth) > 0);
  /** The part of `r` a person sees: clipped by every ancestor that clips, up to the island. */
  const seen = (el: Element, island: Element, r: DOMRect, self = false): { left: number; right: number } | null => {
    let [left, right] = [r.left, r.right];
    // Text is clipped by the element that holds it too (an ellipsis), a box only by those around it.
    for (let a = self ? el : el.parentElement; a && a !== island; a = a.parentElement) {
      if (getComputedStyle(a).overflowX === "visible") continue;
      const ar = a.getBoundingClientRect();
      [left, right] = [Math.max(left, ar.left), Math.min(right, ar.right)];
    }
    return right - left > 1 ? { left, right } : null;
  };
  const found: AtEdge[] = [];
  const seenKeys = new Set<string>();
  for (const island of document.querySelectorAll(islandSelector)) {
    if (within && !island.closest(within) && !island.querySelector(within)) continue;
    const outer = island.getBoundingClientRect();
    if (outer.width <= 1 || outer.height <= 1) continue;
    // The island's inside: within its border, without a scrollbar.
    const left = outer.left + island.clientLeft;
    const ir = { left, right: left + island.clientWidth, bottom: outer.top + island.clientTop + island.clientHeight };
    // A menu's rows sit --sp-2 in, their text with them.
    const textMin = island.matches(".popover, [role=menu]") ? 8 : TEXT_MIN;
    const add = (el: Element, gap: number): void => {
      const key = `${label(el)}|${label(island)}`;
      if (seenKeys.has(key)) return;
      seenKeys.add(key);
      found.push({ what: label(el), island: label(island).slice(0, 50), gap: Math.round(gap) });
    };
    for (const el of island.querySelectorAll("*")) {
      if (el.closest(bleed) || el.closest("[inert], [hidden], [aria-hidden=true]")) continue;
      // A nested island is measured on its own.
      const inner = el.closest(islandSelector);
      if (inner && inner !== island) continue;
      if (!el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
      const cs = getComputedStyle(el);
      if (cs.clipPath !== "none" || cs.position === "fixed") continue;
      // A filled box: a banner, a field, a button.
      if (filled(cs)) {
        const r = el.getBoundingClientRect();
        const v = r.width > 1 && r.height > 1 ? seen(el, island, r) : null;
        // A full-width band (a bar, a row of the island's own) spans the island on purpose, and
        // a pane or footer that runs down to the island's bottom is part of its frame.
        if (v && v.right - v.left < ir.right - ir.left - 1 && r.bottom < ir.bottom - 1) {
          const gap = Math.min(v.left - ir.left, ir.right - v.right);
          if (gap > -0.5 && gap < BOX_MIN - 0.5) add(el, gap);
        }
      }
      // Text the element itself holds.
      for (const node of el.childNodes) {
        if (node.nodeType !== Node.TEXT_NODE || !(node.textContent ?? "").trim()) continue;
        const range = document.createRange();
        range.selectNodeContents(node);
        for (const r of range.getClientRects()) {
          const v = seen(el, island, r, true);
          if (!v) continue;
          const gap = Math.min(v.left - ir.left, ir.right - v.right);
          // Past the edge is overflow (harsh-kit's checks), not missing padding.
          if (gap > -0.5 && gap < textMin - 0.5) {
            add(el, gap);
            break;
          }
        }
      }
    }
  }
  return found;
}
