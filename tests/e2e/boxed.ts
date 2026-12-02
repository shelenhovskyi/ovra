// Controls that stick out of the box drawn around them. A button, field or tab
// sits inside the nearest box it is drawn in (a card, a warning panel, a menu,
// a capsule field): one that pokes past that box's edge looks broken, as the
// owner's Mac build showed on 2026-12-02 (a long "Give full access..." button
// out of its warning panel and out of the menu). `controlsOutOfBox` runs in
// the page: it lists each shown control whose border box reaches more than
// 1 px past its nearest ancestor that draws a background, border or shadow.
// A box that scrolls shows the rest when scrolled and is left out.

/** One control found outside its box. */
export type OutOfBox = { control: string; box: string; by: number };

export function controlsOutOfBox(within: string | null): OutOfBox[] {
  const root = within ? document.querySelector(within) : document.body;
  if (!root) return [];
  const label = (el: Element): string => {
    const id = el.getAttribute("data-testid") ?? el.getAttribute("aria-label");
    const text = (el.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, 40);
    const cls = [...el.classList].filter((c) => !c.startsWith("svelte-")).join(".");
    return `${el.tagName.toLowerCase()}${cls ? `.${cls}` : ""}${id ? ` [${id}]` : ""}${text ? ` "${text}"` : ""}`;
  };
  const clear = (colour: string): boolean =>
    colour === "transparent" || /rgba\(.*,\s*0\)$/.test(colour) || /\/\s*0\)$/.test(colour);
  /** Draws an edge a person sees: a fill, a border or a shadow. */
  const drawn = (cs: CSSStyleDeclaration): boolean =>
    cs.display !== "contents" &&
    (!clear(cs.backgroundColor) ||
      cs.backgroundImage !== "none" ||
      cs.boxShadow !== "none" ||
      (["Top", "Right", "Bottom", "Left"] as const).some(
        (s) => cs[`border${s}Style`] !== "none" && Number.parseFloat(cs[`border${s}Width`]) > 0,
      ));
  const found: OutOfBox[] = [];
  const controls = root.querySelectorAll<HTMLElement>(
    "button, input:not([type=hidden]), textarea, select, [role=button], [role=tab], a.btn",
  );
  for (const control of controls) {
    if (control.closest("[inert], [hidden]")) continue;
    if (!control.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue;
    const r = control.getBoundingClientRect();
    // Visually hidden controls for screen readers are 1 px on purpose.
    if (r.width <= 1 || r.height <= 1) continue;
    // Placed absolutely (a corner button, a menu), it belongs to its containing block, not the boxes it leaves.
    let skipTo: Element | null = null;
    for (
      let a = control.parentElement, from: Element = control;
      a && a !== document.body;
      from = a, a = a.parentElement
    ) {
      const position = getComputedStyle(from).position;
      if (position === "fixed") break;
      if (position === "absolute" && !skipTo) skipTo = (from as HTMLElement).offsetParent;
      if (skipTo) {
        if (a !== skipTo) continue;
        skipTo = null;
      }
      const cs = getComputedStyle(a);
      if (/auto|scroll/.test(`${cs.overflowX} ${cs.overflowY}`)) break;
      if (!drawn(cs)) continue;
      const b = a.getBoundingClientRect();
      const by = Math.max(b.left - r.left, r.right - b.right, b.top - r.top, r.bottom - b.bottom);
      if (by > 1) found.push({ control: label(control), box: label(a).slice(0, 60), by: Math.round(by) });
      break;
    }
  }
  return found;
}
