// Side-by-side diffs (ideas 2026-12-09, 4): the old text on the left, the
// new on the right, a part's removed and added lines paired row by row, so
// a big change reads as before and after. One choice for the whole app,
// kept in the page's storage; a pane narrower than `SIDE_MIN_PX` shows
// inline whatever the choice, as two columns there would wrap every line.

const KEY = "ovra.diff.side-by-side";
/** Below this width a diff is inline. */
export const SIDE_MIN_PX = 720;

type Store = Pick<Storage, "getItem" | "setItem">;

function storage(): Store | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

class DiffLayout {
  #side = $state(false);

  constructor(private readonly store: Store | null) {
    try {
      this.#side = store?.getItem(KEY) === "1";
    } catch {
      // Storage refused: inline until the person switches.
    }
  }

  /** The person chose side by side. */
  get side(): boolean {
    return this.#side;
  }

  set side(value: boolean) {
    this.#side = value;
    try {
      this.store?.setItem(KEY, value ? "1" : "0");
    } catch {
      // Quota or disabled storage: the choice lasts as long as the page.
    }
  }

  /** Whether a pane `width` px wide shows side by side. */
  fits(width: number): boolean {
    return this.#side && width >= SIDE_MIN_PX;
  }
}

export const diffLayout = new DiffLayout(storage());

type Kind = "context" | "added" | "removed" | "note" | (string & {});

/**
 * One row of a side-by-side part: the line on the left (old), the line on the
 * right (new), as indexes into the part's lines. An unchanged line is on both
 * sides (the same index twice); a note spans the row (`note`).
 */
export type SideRow = { left: number | null; right: number | null; note?: true };

/** Pairs a part's lines into rows: each run of removed lines beside the added lines that follow it. */
export function sideRows(lines: readonly { kind: Kind }[]): SideRow[] {
  const rows: SideRow[] = [];
  let i = 0;
  while (i < lines.length) {
    const kind = lines[i]?.kind;
    if (kind === "removed" || kind === "added") {
      const removed: number[] = [];
      const added: number[] = [];
      while (lines[i]?.kind === "removed") removed.push(i++);
      while (lines[i]?.kind === "added") added.push(i++);
      for (let k = 0; k < Math.max(removed.length, added.length); k++)
        rows.push({ left: removed[k] ?? null, right: added[k] ?? null });
    } else if (kind === "note") {
      rows.push({ left: i, right: i, note: true });
      i++;
    } else {
      rows.push({ left: i, right: i });
      i++;
    }
  }
  return rows;
}

/** Tells `set` the element's width now and each time it changes. */
export function watchWidth(set: (width: number) => void) {
  return (node: HTMLElement): (() => void) | undefined => {
    set(node.clientWidth);
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => set(node.clientWidth));
    observer.observe(node);
    return () => observer.disconnect();
  };
}
