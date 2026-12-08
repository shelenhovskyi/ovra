// A button with no air round it. The owner's Mac build showed the git panel's
// filled "Upload 10" button 4 px under the side header's divider while the
// branch name beside it had its room (2026-12-08). `crowdedButtons` runs in
// the page: for every shown button that draws a fill or an outline it finds
// the nearest line or box on each side and lists it when that is closer than
// --sp-2 (8 px):
// - a divider: a border side, an <hr> or [role=separator] that runs past the
//   button above, below or beside it;
// - the edge of the box it sits in, where that edge is drawn (a border, or a
//   fill other than the ground round the box); a field or capsule that holds a
//   button (a composer with its send button) needs only --sp-1;
// - another filled control (a button, a field) in its row or column, unless
//   the two are joined (0 px apart, a segmented control).
// The button's own focus ring is not measured. Code, terminals and diffs are
// left out. Not in the required e2e: `just ux tests/e2e/ux/clearance.ts`.

/** One button too close to something. */
export type Crowded = { what: string; near: string; side: "top" | "bottom" | "left" | "right"; gap: number };

/** With `within`, only the buttons in it are measured. */
export function crowdedButtons(within: string | null = null): Crowded[] {
  const MIN = 8;
  const MIN_HELD = 4;
  const skip = ".cm-editor, .xterm, pre, table, iframe, canvas";
  const label = (el: Element): string => {
    const id = el.getAttribute("data-testid") ?? el.getAttribute("aria-label");
    const text = (el.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, 32);
    const cls = [...el.classList].filter((c) => !c.startsWith("svelte-")).join(".");
    return `${el.tagName.toLowerCase()}${cls ? `.${cls}` : ""}${id ? ` [${id}]` : ""}${text ? ` "${text}"` : ""}`;
  };
  const clear = (colour: string): boolean =>
    colour === "transparent" || /rgba\(.*,\s*0\)$/.test(colour) || /\/\s*0\)$/.test(colour);
  const sides = ["top", "bottom", "left", "right"] as const;
  type Side = (typeof sides)[number];
  const cap = (s: Side): string => s[0]?.toUpperCase() + s.slice(1);
  const drawn = (cs: CSSStyleDeclaration, s: Side): boolean => {
    const k = cap(s);
    const style = cs.getPropertyValue(`border-${s}-style`);
    return (
      style !== "none" &&
      style !== "hidden" &&
      Number.parseFloat(cs.getPropertyValue(`border-${s}-width`)) > 0 &&
      !clear(cs.getPropertyValue(`border-${s}-color`)) &&
      k.length > 0
    );
  };
  const ground = (el: Element | null): string => {
    for (let a = el; a; a = a.parentElement) {
      const bg = getComputedStyle(a).backgroundColor;
      if (!clear(bg)) return bg;
    }
    return "rgb(255, 255, 255)";
  };
  const shown = (el: Element): boolean =>
    !el.closest("[inert], [hidden], [aria-hidden=true]") &&
    el.checkVisibility({ opacityProperty: true, visibilityProperty: true });
  const filled = (el: Element): boolean => {
    const cs = getComputedStyle(el);
    return !clear(cs.backgroundColor) || sides.some((s) => drawn(cs, s));
  };
  // A control a person would read as a box of its own.
  const CONTROLS =
    "button, .btn, input:not([type=checkbox]):not([type=radio]), select, textarea, [role=button], [role=tab]";
  const root = within ? document.querySelector(within) : document;
  const found: Crowded[] = [];
  if (!root) return found;
  const buttons = [...root.querySelectorAll<HTMLElement>("button, .btn, [role=button]")].filter((b) => {
    // A menu's item or a list's row is a band of its list, not a button standing on its own.
    if (b.matches("[role=menuitem], [role=menuitemradio], [role=menuitemcheckbox], [role=option], [role=tab]"))
      return false;
    if (b.closest(skip) || !shown(b) || !filled(b)) return false;
    const r = b.getBoundingClientRect();
    if (r.width < 8 || r.height < 8) return false;
    // Seen, not covered or scrolled away.
    const hit = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
    return !!hit && (b === hit || b.contains(hit));
  });
  // Lines: drawn border sides and separators of every shown element.
  type Line = { el: Element; left: number; right: number; top: number; bottom: number };
  const lines: Line[] = [];
  const boxes: Line[] = [];
  for (const el of document.querySelectorAll("body *")) {
    if (el.closest(skip) || el.closest("svg") || !shown(el)) continue;
    const r = el.getBoundingClientRect();
    if (r.width < 1 || r.height < 1) continue;
    // Under a dialog or a sheet: not seen.
    const hit = document.elementFromPoint(
      Math.min(Math.max(r.left + r.width / 2, 0), innerWidth - 1),
      Math.min(Math.max(r.top + r.height / 2, 0), innerHeight - 1),
    );
    if (!hit || !(hit === el || el.contains(hit) || hit.contains(el) || hit.closest("*") === el.parentElement)) {
      if (!hit || !el.parentElement?.contains(hit)) continue;
    }
    const cs = getComputedStyle(el);
    if (cs.position === "fixed" && el.closest("[role=tooltip]")) continue;
    const thin = (r.height <= 2 || r.width <= 2) && !clear(cs.backgroundColor);
    // A separator that draws nothing at rest (a splitter's hit area between islands) is no line.
    const inked =
      filled(el) ||
      ["::before", "::after"].some((p) => {
        const pcs = getComputedStyle(el, p);
        return pcs.content !== "none" && pcs.opacity !== "0" && !clear(pcs.backgroundColor);
      });
    if ((el.matches("hr, [role=separator]") && inked) || thin) {
      lines.push({ el, left: r.left, right: r.right, top: r.top, bottom: r.bottom });
      continue;
    }
    if (drawn(cs, "top")) lines.push({ el, left: r.left, right: r.right, top: r.top, bottom: r.top + 1 });
    if (drawn(cs, "bottom")) lines.push({ el, left: r.left, right: r.right, top: r.bottom - 1, bottom: r.bottom });
    if (drawn(cs, "left")) lines.push({ el, left: r.left, right: r.left + 1, top: r.top, bottom: r.bottom });
    if (drawn(cs, "right")) lines.push({ el, left: r.right - 1, right: r.right, top: r.top, bottom: r.bottom });
    if (el.matches(CONTROLS) && filled(el))
      boxes.push({ el, left: r.left, right: r.right, top: r.top, bottom: r.bottom });
  }
  const seenKeys = new Set<string>();
  const add = (b: Element, near: Element, side: Side, gap: number): void => {
    const key = `${label(b)}|${side}`;
    if (seenKeys.has(key)) return;
    seenKeys.add(key);
    found.push({ what: label(b), near: label(near).slice(0, 60), side, gap: Math.round(gap) });
  };
  const OVERLAP = 2;
  for (const b of buttons) {
    const r = b.getBoundingClientRect();
    // A segment of a segmented control (a capsule holding two or more buttons) sits close on purpose.
    const group = b.parentElement?.closest(".seg, [role=tablist], [role=radiogroup], [role=group]");
    const segment =
      !!group && group.getBoundingClientRect().height < r.height * 2 && group.querySelectorAll(CONTROLS).length > 1;
    if (segment) continue;
    // A row that spans the list it is in (Settings' rows) is a band of that list.
    const box = b.parentElement?.closest("ul, ol, [role=list], .rows, .box");
    if (box) {
      const br = box.getBoundingClientRect();
      if (r.width >= br.width - 2) continue;
    }
    const near = (o: Line, allowJoined: boolean): void => {
      if (o.el === b || b.contains(o.el) || o.el.contains(b)) return;
      const xs = Math.min(r.right, o.right) - Math.max(r.left, o.left);
      const ys = Math.min(r.bottom, o.bottom) - Math.max(r.top, o.top);
      const check = (side: Side, gap: number): void => {
        if (gap > (allowJoined ? 0.5 : -0.5) && gap < MIN - 0.5) add(b, o.el, side, gap);
      };
      if (xs > OVERLAP) {
        if (o.bottom <= r.top + 0.5) check("top", r.top - o.bottom);
        else if (o.top >= r.bottom - 0.5) check("bottom", o.top - r.bottom);
      } else if (ys > OVERLAP) {
        if (o.right <= r.left + 0.5) check("left", r.left - o.right);
        else if (o.left >= r.right - 0.5) check("right", o.left - r.right);
      }
    };
    for (const line of lines) near(line, false);
    for (const box of boxes) near(box, true);
    // The box it sits in: the nearest drawn edge on each side.
    const open = new Set<Side>(sides);
    for (let a = b.parentElement; a && a !== document.body && open.size > 0; a = a.parentElement) {
      const cs = getComputedStyle(a);
      const ar = a.getBoundingClientRect();
      const fill = !clear(cs.backgroundColor) && cs.backgroundColor !== ground(a.parentElement);
      const held = a.matches(CONTROLS) || ar.height < r.height * 2;
      const scrollsY = /auto|scroll/.test(cs.overflowY) && a.scrollHeight > a.clientHeight;
      const scrollsX = /auto|scroll/.test(cs.overflowX) && a.scrollWidth > a.clientWidth;
      for (const side of [...open]) {
        if (!(fill || drawn(cs, side))) continue;
        open.delete(side);
        // Content that scrolls under an edge meets it on purpose.
        if ((scrollsY && (side === "top" || side === "bottom")) || (scrollsX && (side === "left" || side === "right")))
          continue;
        const edge =
          side === "top"
            ? r.top - (ar.top + a.clientTop)
            : side === "bottom"
              ? ar.top + a.clientTop + a.clientHeight - r.bottom
              : side === "left"
                ? r.left - (ar.left + a.clientLeft)
                : ar.left + a.clientLeft + a.clientWidth - r.right;
        const min = held ? MIN_HELD : MIN;
        if (edge > -0.5 && edge < min - 0.5) add(b, a, side, edge);
      }
    }
  }
  return found;
}
