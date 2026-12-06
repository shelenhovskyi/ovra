// Windowing for the git diff: a long diff draws only the lines near the
// screen, so WebKit does not lay out and paint thousands of rows (each with
// sticky line numbers) at every scrolled frame (docs/design/scrolling.md).

/** A diff with at most this many lines is drawn whole: cheap, and every line is there for a screen reader. */
export const WINDOW_FROM = 300;
/** Lines drawn above and below the screen, so a fast flick does not show blank rows. */
export const OVERSCAN = 40;
/** Lines drawn before the first layout tells where the hunks are. */
export const FIRST_DRAW = 120;

/** One hunk's lines drawn: `start` up to (not including) `end`. */
export type Span = { start: number; end: number };

/**
 * The lines of each hunk to draw. `counts` are the hunks' line counts, `tops`
 * where each hunk's lines start in the scroller's content (px), `rowPx` one
 * line's height. `rowPx` null means not laid out yet (draw the first
 * FIRST_DRAW lines), 0 means nothing lays out (tests: draw all).
 */
export function windowSpans(
  counts: readonly number[],
  tops: readonly number[] | null,
  rowPx: number | null,
  scrollTop: number,
  viewHeight: number,
  overscan = OVERSCAN,
): Span[] {
  const total = counts.reduce((sum, n) => sum + n, 0);
  if (total <= WINDOW_FROM || rowPx === 0) return counts.map((n) => ({ start: 0, end: n }));
  if (rowPx === null || !tops || tops.length !== counts.length) {
    let left = FIRST_DRAW;
    return counts.map((n) => {
      const end = Math.max(0, Math.min(n, left));
      left -= end;
      return { start: 0, end };
    });
  }
  return counts.map((n, k) => {
    const top = tops[k] ?? 0;
    const first = Math.floor((scrollTop - top) / rowPx) - overscan;
    const last = Math.ceil((scrollTop + viewHeight - top) / rowPx) + overscan;
    const start = Math.max(0, Math.min(n, first));
    return { start, end: Math.max(start, Math.min(n, last)) };
  });
}

/** The line numbers in `span`, with `pinned` ones (a selection's ends) outside it kept, in order. */
export function drawnLines(span: Span, pinned: readonly number[]): number[] {
  const out: number[] = [];
  for (let j = span.start; j < span.end; j++) out.push(j);
  const extra = pinned.filter((j) => j < span.start || j >= span.end);
  if (extra.length === 0) return out;
  return [...new Set([...out, ...extra])].sort((a, b) => a - b);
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
