// Windowing for long line lists: only the rows on screen are in the DOM.

/** Lists up to this many rows are rendered in full, so selecting and copying all of it works. */
export const RENDER_ALL_BELOW = 2000;

/**
 * How far down the list the screen starts (`shift`, added to the list's own
 * scroll) and how tall it can be (`cap`). A list that grows to its full height
 * inside a pane that scrolls (a diff in the review's file pane) does not
 * scroll itself; the pane moves it, and the screen bounds what can be seen.
 */
export function shownWindow(
  listTop: number,
  outer: { top: number; height: number } | null,
  screen: number,
): { shift: number; cap: number } {
  if (!outer) return { shift: 0, cap: screen };
  return { shift: Math.max(0, outer.top - listTop), cap: Math.min(outer.height, screen) };
}

export function visibleRange(
  count: number,
  scrollTop: number,
  height: number,
  rowHeight: number,
  overscan = 30,
): { start: number; end: number } {
  if (count <= RENDER_ALL_BELOW) return { start: 0, end: count };
  const start = Math.max(0, Math.min(count, Math.floor(scrollTop / rowHeight) - overscan));
  const end = Math.min(count, Math.ceil((scrollTop + Math.max(height, rowHeight)) / rowHeight) + overscan);
  return { start, end: Math.max(start, end) };
}
