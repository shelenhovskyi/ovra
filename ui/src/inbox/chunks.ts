// Windowing for the review diff (HunkDiff). Its lines wrap and carry
// comments, so they have no fixed height: a long diff is cut into chunks of
// lines, and a chunk far from the screen is an empty box as tall as it was
// when last drawn, or as tall as its lines are estimated to wrap to
// (docs/design/scrolling.md).

import { columns } from "../viewers/lines";
import type { HunkLine } from "./hunks";

/** A diff with at most this many lines is drawn whole. */
export const WINDOW_FROM = 300;
/** Lines in one chunk. */
export const CHUNK = 40;
/** Chunks drawn before the first layout says where the screen is. */
export const FIRST_CHUNKS = 3;
/** How far beyond the screen chunks are drawn, in px. */
export const MARGIN_PX = 1200;

/** One chunk of a part: its id, where its lines start in the part, and how many. */
export type Chunk = { id: string; start: number; count: number };

/** The chunks of a part of `count` lines named `key`. */
export function chunksOf(key: string, count: number): Chunk[] {
  const out: Chunk[] = [];
  for (let start = 0; start < count; start += CHUNK)
    out.push({ id: `${key}#${start / CHUNK}`, start, count: Math.min(CHUNK, count - start) });
  return out;
}

/** What a line box measures: a code line's height, the least height of a row, and how many columns fit. */
export type Metrics = { line: number; row: number; cols: number };

/** How tall `lines` are estimated to be drawn, each wrapped to `m.cols` columns. */
export function estimate(lines: readonly HunkLine[], m: Metrics): number {
  let px = 0;
  for (const line of lines) {
    const wraps = Math.max(1, Math.ceil(columns(line.text) / Math.max(1, m.cols)));
    px += Math.max(m.row, wraps * m.line);
  }
  return Math.round(px);
}
