// The widths the person dragged in the window (ListShell): the list's, in
// pixels, and the side's, as its share of the room it splits with the
// conversation, so it keeps its proportion when the window changes size.
// Kept across restarts; null leaves the width to the layout's own default.
// The list dragged narrower than its rows' names need folds to its glyphs
// ("rail"); dragging it out again unfolds it. It never folds by itself.
// The side's Full (its expand button) lies over the window whatever the
// share is.

/** The list (the project rail and its panel) is never narrower than its rows' names need, nor wider than this. */
export const LIST_MIN = 256;
export const LIST_MAX = 536;
/** The folded list: the project rail and the panel's glyphs (List's `narrow`, owner's design R8). */
export const RAIL_W = 120;
/** How long folding to the glyphs and back glides: --dur-3 (shell/theme.css). */
export const FOLD_MS = 240;
/** Dragged narrower than this, the list folds to its glyphs; halfway between the two. */
export const RAIL_SNAP = Math.round((RAIL_W + LIST_MIN) / 2);
/** The conversation keeps this much room whatever is dragged. */
export const CENTRE_MIN = 360;
/** The side's tabs need this much (ListShell's `--side-min`). */
export const SIDE_MIN = 320;

export type Split = { list: number | "rail" | null; side: number | null };

const KEY = "ovra.split";

function store(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

function inRange(value: unknown, low: number, high: number): number | null {
  return typeof value === "number" && Number.isFinite(value) && value >= low && value <= high ? value : null;
}

/** The kept widths; anything unreadable is left to the default. */
export function loadSplit(): Split {
  try {
    const raw = JSON.parse(store()?.getItem(KEY) ?? "{}") as Record<string, unknown> | null;
    const list = raw?.list === "rail" ? "rail" : inRange(raw?.list, LIST_MIN, LIST_MAX);
    return { list, side: inRange(raw?.side, 0.05, 0.95) };
  } catch {
    return { list: null, side: null };
  }
}

export function saveSplit(split: Split): void {
  try {
    if (split.list === null && split.side === null) store()?.removeItem(KEY);
    else store()?.setItem(KEY, JSON.stringify(split));
  } catch {
    // A full or blocked store only loses the memory.
  }
}

/** The widest the list may be in `room` pixels (the list, its handle and the centre). */
export function listMax(room: number): number {
  return Math.max(LIST_MIN, Math.min(LIST_MAX, room - CENTRE_MIN - HANDLE));
}

/** A dragged list width, kept inside its limits. */
export function clampList(width: number, room: number): number {
  return Math.round(Math.min(listMax(room), Math.max(LIST_MIN, width)));
}

/** A dragged list width: folded to its glyphs below `RAIL_SNAP`, else kept inside its limits. */
export function dragList(width: number, room: number): number | "rail" {
  return width < RAIL_SNAP ? "rail" : clampList(width, room);
}

/** The handles' width: they lie in the gaps between the islands (`--gap-island`). */
export const HANDLE = 8;

/** The widest the side may be in `room` pixels (the conversation, the handle and the side). */
export function sideMax(room: number): number {
  return Math.max(SIDE_MIN, room - CENTRE_MIN - HANDLE);
}

/** A dragged side width as its share of `room`, kept inside its limits. */
export function sideShare(width: number, room: number): number | null {
  if (room <= 0) return null;
  const share = Math.min(sideMax(room), Math.max(SIDE_MIN, width)) / room;
  return Math.round(Math.min(0.95, Math.max(0.05, share)) * 1000) / 1000;
}
