// Marks on a long conversation's scroll track (ideas 2026-12-09, 16): where
// the person wrote, where something waits for them and where something
// failed, so hundreds of steps need no blind scrolling. Places come from the
// rows' offsets, read when the conversation changes size, never while it
// scrolls.

export type MarkKind = "mine" | "waits" | "error";
/** A row to mark: its kind and where it starts in the scrolled content (px). */
export type Row = { kind: MarkKind; top: number };
/** A tick: its kind, the row it scrolls to, and where it sits on the track (0 to 1). */
export type Mark = { kind: MarkKind; top: number; at: number };

/** Marks show only on a conversation this many screens long or longer. */
const SCREENS = 3;
/** Ticks closer than this on the track (a share of its height) are one: the one that matters most stays. */
const MIN_GAP = 0.004;
const RANK: Record<MarkKind, number> = { mine: 0, waits: 1, error: 2 };

export function isMarkKind(value: string | undefined): value is MarkKind {
  return value === "mine" || value === "waits" || value === "error";
}

/** The ticks for `rows` of a content `height` px tall seen through `view` px; none when it is short. */
export function marksOf(rows: readonly Row[], height: number, view: number): Mark[] {
  if (view <= 0 || height <= SCREENS * view) return [];
  const out: Mark[] = [];
  for (const row of [...rows].sort((a, b) => a.top - b.top)) {
    const at = Math.min(1, Math.max(0, row.top / height));
    const last = out.at(-1);
    if (last && at - last.at < MIN_GAP) {
      if (RANK[row.kind] > RANK[last.kind]) out[out.length - 1] = { ...row, at: last.at };
      continue;
    }
    out.push({ kind: row.kind, top: row.top, at });
  }
  return out;
}

/** Whether two lists of ticks draw the same. */
export function sameMarks(a: readonly Mark[], b: readonly Mark[]): boolean {
  return a.length === b.length && a.every((m, i) => m.kind === b[i]?.kind && m.at === b[i]?.at && m.top === b[i]?.top);
}
