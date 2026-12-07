// A button's label or icon too close to the capsule's own ends, or sitting
// nearer one end than the other. The owner's Mac build showed "Open the
// activity log >" with its label against the left end and the chevron well
// in from the right (2026-12-04): the panel had taken the capsule's padding
// away. `crampedButtons` runs in the page: it lists every shown `.btn` (not
// an icon-only circle) whose drawn content, the text and the icons' ink
// rather than their square boxes, and empty marks such as a dot, starts or ends closer than --sp-2 (8 px)
// to the capsule's edge, or, in a capsule that centres its content, sits
// more than 4 px nearer one end than the other.

/** One button whose content is cramped or lopsided. */
export type Cramped = { what: string; left: number; right: number };

/** With `within`, only the buttons in it are measured. */
export function crampedButtons(within: string | null = null): Cramped[] {
  const MIN = 8;
  const SKEW = 4;
  const label = (el: Element): string => {
    const id = el.getAttribute("data-testid") ?? el.getAttribute("aria-label");
    const text = (el.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, 40);
    const cls = [...el.classList].filter((c) => !c.startsWith("svelte-")).join(".");
    return `${el.tagName.toLowerCase()}${cls ? `.${cls}` : ""}${id ? ` [${id}]` : ""}${text ? ` "${text}"` : ""}`;
  };
  const root = within ? document.querySelector(within) : document;
  const found: Cramped[] = [];
  if (!root) return found;
  for (const button of root.querySelectorAll(".btn:not(.icon)")) {
    if (button.closest("[inert], [hidden], [aria-hidden=true]")) continue;
    if (!button.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
    const box = button.getBoundingClientRect();
    if (box.width <= 1 || box.height <= 1) continue;
    const cs = getComputedStyle(button);
    // A label cut short with an ellipsis fills its capsule on purpose.
    if (cs.overflow !== "visible" && button.scrollWidth > button.clientWidth) continue;
    let [left, right] = [Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY];
    const take = (r: { left: number; right: number; width: number }): void => {
      if (r.width <= 0) return;
      left = Math.min(left, r.left);
      right = Math.max(right, r.right);
    };
    let text = false;
    const walker = document.createTreeWalker(button, NodeFilter.SHOW_TEXT);
    for (let n = walker.nextNode(); n; n = walker.nextNode()) {
      const holder = n.parentElement;
      if (!(n.textContent ?? "").trim() || !holder?.checkVisibility()) continue;
      // Text kept for screen readers only is clipped to nothing.
      if (getComputedStyle(holder).clipPath !== "none" || holder.closest(".visually-hidden, .sr-only")) continue;
      // A label cut short inside the button (kit/Cut.svelte) fills its capsule on purpose too.
      if (getComputedStyle(holder).overflow !== "visible" && holder.scrollWidth > holder.clientWidth) {
        text = false;
        break;
      }
      const range = document.createRange();
      range.selectNodeContents(n);
      for (const r of range.getClientRects()) take(r);
      text = true;
    }
    // An icon alone (a tab whose name is read out) is a square of its own.
    if (!text) continue;
    for (const svg of button.querySelectorAll("svg")) {
      if (!svg.checkVisibility()) continue;
      const r = svg.getBoundingClientRect();
      const view = svg.viewBox.baseVal;
      if (!view || view.width === 0) {
        take(r);
        continue;
      }
      // The ink, not the square: a chevron's lines sit in the middle of its 24 units.
      const ink = svg.getBBox();
      const stroke = Number.parseFloat(getComputedStyle(svg).strokeWidth) || 0;
      const scale = r.width / view.width;
      take({
        left: r.left + (ink.x - view.x - stroke / 2) * scale,
        right: r.left + (ink.x - view.x + ink.width + stroke / 2) * scale,
        width: ink.width,
      });
    }
    // A drawn mark without text or ink of its own (the running dot) is content too.
    for (const mark of button.querySelectorAll<HTMLElement>("[aria-hidden=true]:not(svg):empty")) {
      const r = mark.getBoundingClientRect();
      // A layer under the whole capsule is not a mark.
      if (mark.checkVisibility() && r.width < box.width / 3) take(r);
    }
    if (left === Number.POSITIVE_INFINITY) continue;
    const gap = { left: left - box.left, right: box.right - right };
    const centred = /center/.test(cs.justifyContent) || cs.textAlign === "center";
    if (Math.min(gap.left, gap.right) < MIN - 0.5 || (centred && Math.abs(gap.left - gap.right) > SKEW + 0.5))
      found.push({ what: label(button), left: Math.round(gap.left), right: Math.round(gap.right) });
  }
  return found;
}

// A file's pill in a message (agents/inline.ts): in the box, drawn on the
// layer under the field, and in the sent message. The owner's Mac build showed
// the box's icon against the ground's left end (2026-12-07). `crampedPills`
// lists every shown pill whose icon ink starts closer than 3 px to the
// ground's start, whose name sits closer than 3 px to the icon or to the
// ground's end, or whose icon sits more than 4 px nearer its end than the
// name does to the other.

/** With `within`, only the pills in it are measured. */
export function crampedPills(within: string | null = null): Cramped[] {
  const MIN = 3;
  const SKEW = 4;
  const root = within ? document.querySelector(within) : document;
  const found: Cramped[] = [];
  if (!root) return found;
  for (const pill of root.querySelectorAll<HTMLElement>("[data-testid=context-pills] .pill, [data-testid=sent-pill]")) {
    if (!pill.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
    // A pill the line breaks in two has a ground per line; its first is measured.
    const ground = pill.getClientRects()[0];
    const name = [...pill.childNodes].find((n) => n.nodeType === Node.TEXT_NODE && (n.textContent ?? "").trim());
    if (!ground || ground.width <= 1 || !name) continue;
    const range = document.createRange();
    range.selectNodeContents(name);
    const text = range.getClientRects()[0];
    if (!text) continue;
    let ink: { left: number; right: number } | undefined;
    const img = pill.querySelector("img");
    const svg = pill.querySelector("svg");
    if (img?.checkVisibility()) ink = img.getBoundingClientRect();
    else if (svg?.checkVisibility()) {
      const r = svg.getBoundingClientRect();
      const view = svg.viewBox.baseVal;
      const box = svg.getBBox();
      const stroke = Number.parseFloat(getComputedStyle(svg).strokeWidth) || 0;
      const scale = r.width / view.width;
      ink = {
        left: r.left + (box.x - view.x - stroke / 2) * scale,
        right: r.left + (box.x - view.x + box.width + stroke / 2) * scale,
      };
    }
    if (!ink) continue;
    const start = ink.left - ground.left;
    const between = text.left - ink.right;
    const end = ground.right - text.right;
    if (Math.min(start, between, end) < MIN - 0.5 || Math.abs(start - end) > SKEW + 0.5)
      found.push({
        what: `pill "${(name.textContent ?? "").trim()}"`,
        left: Math.round(start * 10) / 10,
        right: Math.round(end * 10) / 10,
      });
  }
  return found;
}
