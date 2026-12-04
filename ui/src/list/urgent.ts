// The most urgent state among a project's tasks and their parts, for a folded
// block's one glyph: what waits for the person, then a check that failed,
// then what is ready for review, then work going on. Nothing for a quiet project.

import type { Card } from "../home/cards";
import type { Word } from "../kit/status";

const ORDER: readonly Word[] = [
  "asks-you",
  "wants-approval",
  "check-failed",
  "setup-failed",
  "waits-for-plan",
  "tries-again",
  "ready-for-review",
  "working",
  "queued",
];

export function urgent(cards: readonly Card[]): Word | null {
  const words = new Set(cards.flatMap((c) => [c.word, ...c.parts.map((p) => p.word)]));
  return ORDER.find((w) => words.has(w)) ?? null;
}
