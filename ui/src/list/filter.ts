// The panel's filter (owner's rail design, R4): words that a task's name or
// one of its agents' names hold, and at most one state chip (Needs you,
// Working, Ready). Done tasks are filtered alike, so a match there shows in
// the Done block. Pure.

import type { Card } from "../home/cards";
import type { Word } from "../kit/status";

export type Chip = "needs" | "working" | "ready";

export const CHIPS: { chip: Chip; label: string }[] = [
  { chip: "needs", label: "Needs you" },
  { chip: "working", label: "Working" },
  { chip: "ready", label: "Ready" },
];

const WORKING: ReadonlySet<Word> = new Set(["working", "background", "queued", "waits-for-plan", "tries-again"]);
const ASKS: ReadonlySet<Word> = new Set(["asks-you", "wants-approval", "check-failed", "setup-failed", "failed"]);

function inState(card: Card, chip: Chip): boolean {
  const words = [card.word, ...card.parts.map((p) => p.word)];
  if (chip === "needs") return (card.needs !== null && card.needs !== "review") || words.some((w) => ASKS.has(w));
  if (chip === "ready") return card.needs === "review" || words.includes("ready-for-review");
  return words.some((w) => WORKING.has(w));
}

/** Whether `card` stays under `query` (case and outer spaces ignored) and `chip`. */
export function matches(card: Card, query: string, chip: Chip | null): boolean {
  const q = query.trim().toLowerCase();
  const named = q === "" || [card.title, ...card.parts.map((p) => p.name)].some((n) => n.toLowerCase().includes(q));
  return named && (chip === null || inState(card, chip));
}

/** `text` cut where `query` stands in it (case ignored), for the matched words to be marked. */
export function marked(text: string, query: string): { before: string; hit: string; after: string } | null {
  const q = query.trim();
  if (!q) return null;
  const at = text.toLowerCase().indexOf(q.toLowerCase());
  if (at < 0) return null;
  return { before: text.slice(0, at), hit: text.slice(at, at + q.length), after: text.slice(at + q.length) };
}
