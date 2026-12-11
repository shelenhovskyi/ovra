// An icon-only button whose icon is not in the middle of its box. The owner's
// Mac build showed the project head's fold chevron 2 px right of its hover
// fill's middle (2026-12-11): the button kept the browser's own padding
// (6 px a side), which left 12 px for a 16 px icon, and WebKit lays an item
// too wide for its grid cell from the cell's start, where Chromium spills it
// out evenly on both sides. So `offCentreIcons` fails on two things, in the
// page: an icon that does not fit the room the button's padding leaves (the
// engines disagree on where it goes, so a Chromium run cannot vouch for the
// Mac), and an icon whose middle is 1 px or more off the button's middle,
// across or down. The icon's square is measured, not its ink: icons are drawn
// in the middle of their 24 units. Text kept for screen readers does not
// count; a button with words that show is measured by insets.ts instead.

/** One icon-only button whose icon overflows its room or sits off its middle. */
export type OffCentre = { what: string; x: number; y: number; room: number };

/** With `within`, only the buttons in it are measured. */
export function offCentreIcons(within: string | null = null): OffCentre[] {
  const OFF = 1;
  const label = (el: Element): string => {
    const id = el.getAttribute("data-testid") ?? el.getAttribute("aria-label");
    const cls = [...el.classList].filter((c) => !c.startsWith("svelte-")).join(".");
    return `${el.tagName.toLowerCase()}${cls ? `.${cls}` : ""}${id ? ` [${id}]` : ""}`;
  };
  const root = within ? document.querySelector(within) : document;
  const found: OffCentre[] = [];
  if (!root) return found;
  for (const button of root.querySelectorAll<HTMLElement>("button, [role=button]")) {
    if (button.closest("[inert], [hidden], [aria-hidden=true]")) continue;
    if (!button.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
    const box = button.getBoundingClientRect();
    if (box.width <= 1 || box.height <= 1) continue;
    // Words that show make it a labelled button, not an icon one.
    let words = false;
    const walker = document.createTreeWalker(button, NodeFilter.SHOW_TEXT);
    for (let n = walker.nextNode(); n && !words; n = walker.nextNode()) {
      const holder = n.parentElement;
      if (!(n.textContent ?? "").trim() || !holder?.checkVisibility()) continue;
      if (holder.closest("svg, .visually-hidden, .sr-only")) continue;
      if (getComputedStyle(holder).clipPath !== "none") continue;
      words = true;
    }
    if (words) continue;
    // The icon itself: a mark laid over it (a dot, a small badge) stands out of the flow.
    let [left, top, right, bottom] = [
      Number.POSITIVE_INFINITY,
      Number.POSITIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
      Number.NEGATIVE_INFINITY,
    ];
    for (const svg of button.querySelectorAll("svg")) {
      if (!svg.checkVisibility()) continue;
      let over = false;
      for (let el: Element | null = svg; el && el !== button; el = el.parentElement)
        if (/absolute|fixed/.test(getComputedStyle(el).position)) over = true;
      if (over) continue;
      const r = svg.getBoundingClientRect();
      left = Math.min(left, r.left);
      top = Math.min(top, r.top);
      right = Math.max(right, r.right);
      bottom = Math.max(bottom, r.bottom);
    }
    if (left === Number.POSITIVE_INFINITY) continue;
    const cs = getComputedStyle(button);
    const px = (v: string) => Number.parseFloat(v) || 0;
    const room = {
      left: box.left + px(cs.borderLeftWidth) + px(cs.paddingLeft),
      right: box.right - px(cs.borderRightWidth) - px(cs.paddingRight),
      top: box.top + px(cs.borderTopWidth) + px(cs.paddingTop),
      bottom: box.bottom - px(cs.borderBottomWidth) - px(cs.paddingBottom),
    };
    const spill = Math.max(room.left - left, right - room.right, room.top - top, bottom - room.bottom);
    const x = (left + right) / 2 - (box.left + box.right) / 2;
    const y = (top + bottom) / 2 - (box.top + box.bottom) / 2;
    if (spill > 0.5 || Math.abs(x) >= OFF || Math.abs(y) >= OFF)
      found.push({
        what: label(button),
        x: Math.round(x * 10) / 10,
        y: Math.round(y * 10) / 10,
        room: Math.round(Math.max(0, spill) * 10) / 10,
      });
  }
  return found;
}
