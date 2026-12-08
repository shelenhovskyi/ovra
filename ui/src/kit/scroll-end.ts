// Room after the last item of a menu or popover once it is long enough to
// scroll (owner, 2026-12-08: at the end of a scroll a clear gap says it is the
// end, not a view that froze). A short one keeps its own even inset: the room
// would show as a band of blank under its last item. Its CSS adds
// `var(--end-room, 0px)` to its padding-bottom; this sets --end-room to
// --scroll-end-pop while its content runs past its height, and to 0 when not.

/** Sets `--end-room` on `node` while its content is taller than it; again whenever either changes size. */
export function scrollEnd(node: HTMLElement): () => void {
  let on = false;
  const check = (): void => {
    // The room is part of the scroll height while it is on: leave it out, or it would keep itself on.
    const room = on ? Number.parseFloat(getComputedStyle(node).getPropertyValue("--end-room")) || 0 : 0;
    const long = node.scrollHeight - room > node.clientHeight + 1;
    if (long === on) return;
    on = long;
    node.style.setProperty("--end-room", long ? "var(--scroll-end-pop)" : "0px");
  };
  // Its own size and its items' (a row that opens, an image that loads).
  // Not in every DOM (component tests): the content's changes are still seen.
  const sized = typeof ResizeObserver === "function" ? new ResizeObserver(check) : null;
  const watch = (): void => {
    sized?.observe(node);
    for (const item of node.children) sized?.observe(item);
  };
  watch();
  check();
  const changed = new MutationObserver(() => {
    watch();
    check();
  });
  changed.observe(node, { childList: true, subtree: true, characterData: true });
  return () => {
    sized?.disconnect();
    changed.disconnect();
  };
}
