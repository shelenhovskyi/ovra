// How wide a task's changes open (Show changes, "Changes N" in the task
// header): over the whole window (Full) in a narrow window, a small laptop or
// a zoomed one, where the side beside the conversation leaves the diff a few
// lines; beside it otherwise. The person's own pick with the side's expand
// button or its key wins from then on, kept apart for narrow and wide windows.

import type { Side } from "../shell/workspace.svelte";

/** Below this window width (CSS pixels, so zoom counts) the changes open Full. */
export const NARROW = 1100;

type Width = Side["width"];
type Kept = { narrow?: Width; wide?: Width };

const KEY = "ovra.changes-width";

function store(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

function kind(windowWidth: number): keyof Kept {
  return windowWidth < NARROW ? "narrow" : "wide";
}

function load(): Kept {
  try {
    const raw = JSON.parse(store()?.getItem(KEY) ?? "{}") as Record<string, unknown> | null;
    const width = (value: unknown): Width | undefined => (value === "side" || value === "full" ? value : undefined);
    return { narrow: width(raw?.narrow), wide: width(raw?.wide) };
  } catch {
    return {};
  }
}

/** The width a task's changes open at in a window `windowWidth` wide. */
export function changesWidth(windowWidth: number = innerWidth): Width {
  return load()[kind(windowWidth)] ?? (windowWidth < NARROW ? "full" : "side");
}

/** The side that shows a task's changes, opened at their width. */
export function changesSide(windowWidth: number = innerWidth): Partial<Side> {
  return { open: true, tab: "changes", scope: "task", width: changesWidth(windowWidth) };
}

/** The person widened or narrowed the changes: they open so from now on, in windows of this kind. */
export function keepChangesWidth(width: Width, windowWidth: number = innerWidth): void {
  try {
    store()?.setItem(KEY, JSON.stringify({ ...load(), [kind(windowWidth)]: width }));
  } catch {
    // A full or blocked store only loses the memory.
  }
}
