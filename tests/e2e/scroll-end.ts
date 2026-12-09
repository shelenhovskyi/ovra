// Room after the last item of whatever scrolls. Owner, 2026-12-08: in every
// list that scrolls, and in the conversations, the end needs a clear gap
// under it, or the person cannot tell the end from a view that froze.
// `shortScrollEnds` runs in the page (page.evaluate); scroll.ts asserts on it
// in e2e, the ux walks (overflow.ts, harsh-list.ts) report it.

/** A scroller whose last item, scrolled to the end, has less room under it than its kind takes. */
export type ShortEnd = { where: string; room: number; need: number; last: string };

/**
 * Everything on the page that scrolls down keeps a clear gap after its last
 * item once scrolled to its end, so the end reads as the end and not as a view
 * that froze (owner, 2026-12-08): --scroll-end-chat in a conversation,
 * --scroll-end-pop in a menu or popover that is long (kit/scroll-end.ts sets
 * its --end-room), --scroll-end in every other list, panel or page. Code,
 * output and fields (pre, textarea, the terminal, the editor, a box marked
 * data-scroll-end="none") scroll as they are. Each scroller is put back where
 * it was.
 */
export function shortScrollEnds(): ShortEnd[] {
  const root = getComputedStyle(document.documentElement);
  const token = (name: string): number => Number.parseFloat(root.getPropertyValue(name));
  const [list, chat, pop] = ["--scroll-end", "--scroll-end-chat", "--scroll-end-pop"].map(token);
  if (!list || !chat || !pop) throw new Error("no --scroll-end tokens");
  const AS_IS = "pre, textarea, .xterm-viewport, .cm-scroller, [data-scroll-end=none]";
  const scrolls = (el: Element): boolean => {
    const y = getComputedStyle(el).overflowY;
    return (y === "auto" || y === "scroll") && el.scrollHeight > el.clientHeight + 1;
  };
  const name = (el: Element): string => {
    const id = el.getAttribute("data-testid");
    const cls = [...el.classList].filter((c) => !c.startsWith("svelte-")).join(".");
    const holder = el.closest("[data-testid]")?.getAttribute("data-testid");
    return `${el.tagName.toLowerCase()}${id ? `[${id}]` : ""}${cls ? `.${cls}` : ""}${holder && holder !== id ? ` in ${holder}` : ""}`;
  };
  const out: ShortEnd[] = [];
  for (const el of document.querySelectorAll<HTMLElement>("body *")) {
    if (el.closest(AS_IS) || !scrolls(el)) continue;
    const box = el.getBoundingClientRect();
    if (box.height < 48 || getComputedStyle(el).visibility === "hidden") continue;
    const was = el.scrollTop;
    el.scrollTop = el.scrollHeight;
    // The scrolled content's last bottom, left out what an inner scroller clips and what is not drawn.
    let end = Number.NEGATIVE_INFINITY;
    let last = "";
    for (const item of el.querySelectorAll("*")) {
      const r = item.getBoundingClientRect();
      if (r.width < 2 || r.height < 2 || getComputedStyle(item).position === "fixed") continue;
      // A closed <details>' body still has a box, but is not drawn; nor is a message's time until it is hovered.
      if (!item.checkVisibility({ visibilityProperty: true, opacityProperty: true })) continue;
      // What wraps all of the content (a popover's card in the place that scrolls it, a list's <ul>):
      // its padding is the room, its own items are the end.
      if (r.height >= el.scrollHeight - 2) continue;
      let clipped = false;
      for (let up = item.parentElement; up && up !== el; up = up.parentElement)
        if (getComputedStyle(up).overflowY !== "visible") clipped = true;
      if (!clipped && r.bottom > end) [end, last] = [r.bottom, name(item)];
    }
    const clip = box.bottom - Number.parseFloat(getComputedStyle(el).borderBottomWidth);
    el.scrollTop = was;
    if (end === Number.NEGATIVE_INFINITY) continue;
    const conversation = el.matches("[data-testid=transcript], [data-testid=centre-body]");
    const need = conversation ? chat : el.style.getPropertyValue("--end-room") ? pop : list;
    const room = Math.round(clip - end);
    if (room < need - 1) out.push({ where: name(el), room, need, last });
  }
  return out;
}
