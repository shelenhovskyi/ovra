// The dots in the Needs you button (owner, 2026-12-06, variant D): each task
// that waits for the person, then each that works now (not one that waits its turn), as its list glyph. A few
// at most: past that a "+N" says how many more.

import type { Card } from "../home/cards";
import { type GlyphKind, WORD_GLYPH } from "../kit/status";

/** Dots drawn before "+N". */
export const DOTS_MAX = 5;

export type Dots = { dots: { id: string; kind: GlyphKind; still: boolean }[]; more: number };

export function dots(cards: readonly Card[]): Dots {
  const waiting = cards.filter((card) => card.needs !== null);
  const working = cards.filter((card) => {
    const glyph = WORD_GLYPH[card.word];
    return card.needs === null && glyph.kind === "working" && !glyph.still;
  });
  const all = [...waiting, ...working].map((card) => {
    const glyph = WORD_GLYPH[card.word];
    return { id: card.id, kind: glyph.kind, still: glyph.still === true };
  });
  return { dots: all.slice(0, DOTS_MAX), more: Math.max(0, all.length - DOTS_MAX) };
}
