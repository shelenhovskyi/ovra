// How far a task's plan is, for the status ring (StatusGlyph, KindIcon's mark).

export type Progress = { done: number; total: number };

/** "2/5", as a card says it (`home/cards.ts` stepsDone); null for anything else. */
export function parseSteps(steps: string | undefined): Progress | null {
  const match = /^(\d+)\/(\d+)$/.exec(steps ?? "");
  if (!match) return null;
  const done = Number(match[1]);
  const total = Number(match[2]);
  return total > 0 && done <= total ? { done, total } : null;
}

/**
 * The share of the ring the turning arc covers. Never less than a short arc,
 * so a plan not begun still turns; never closed while steps remain, so the
 * turn stays visible; with every step done, a ring with a small gap.
 */
export function arcShare({ done, total }: Progress): number {
  if (done >= total) return 0.84;
  return Math.min(Math.max(done / total, 0.12), 0.94);
}

/** The words the tooltip and screen readers get: "2 of 5 steps done". */
export function stepsWords({ done, total }: Progress): string {
  return `${done} of ${total} steps done`;
}
