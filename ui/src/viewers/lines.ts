// Windowing for long line lists: only the rows on screen are in the DOM.

import type { Segment } from "../editor/highlight/static";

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

/** Whether `cp` is drawn two columns wide (East Asian wide characters, emoji), roughly. */
function wide(cp: number): boolean {
  return (
    (cp >= 0x1100 && cp <= 0x115f) ||
    (cp >= 0x2e80 && cp <= 0xa4cf) ||
    (cp >= 0xac00 && cp <= 0xd7a3) ||
    (cp >= 0xf900 && cp <= 0xfaff) ||
    (cp >= 0xfe30 && cp <= 0xfe4f) ||
    (cp >= 0xff00 && cp <= 0xff60) ||
    (cp >= 0xffe0 && cp <= 0xffe6) ||
    (cp >= 0x1f300 && cp <= 0x1faff) ||
    cp >= 0x20000
  );
}

/** How many columns `text` takes in a monospace font, a tab to the next multiple of `tab`. */
export function columns(text: string, tab = 8): number {
  let col = 0;
  for (const ch of text) {
    const cp = ch.codePointAt(0) ?? 0;
    col = ch === "\t" ? col + tab - (col % tab) : col + (wide(cp) ? 2 : 1);
  }
  return col;
}

/** `segments` cut after the first `at` characters of their text, as two lists. */
export function splitSegments(segments: readonly Segment[], at: number): [Segment[], Segment[]] {
  const head: Segment[] = [];
  const rest: Segment[] = [];
  let seen = 0;
  for (const segment of segments) {
    const cut = Math.max(0, Math.min(segment.text.length, at - seen));
    if (cut > 0) head.push({ cls: segment.cls, text: segment.text.slice(0, cut) });
    if (cut < segment.text.length) rest.push({ cls: segment.cls, text: segment.text.slice(cut) });
    seen += segment.text.length;
  }
  return [head, rest];
}
