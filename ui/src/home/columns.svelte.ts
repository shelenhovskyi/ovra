// Where each card is drawn (docs/specs/redesign-board.md, 2.3 and 6.2). A
// card's true column follows its state at once; the column it is drawn in
// follows only when nothing is in use: the pointer is not over the board,
// the keyboard is not in a column, no sheet and no "Needs you" list is open.
// Until then the card is "settled": drawn where it was, with its new word.
// Counts follow the true columns only, so they are right at once.

import type { SessionId } from "../lib/protocol";
import { type Card, type Column, NEEDS_ORDER } from "./cards";

/** What keeps the board in use, so cards stay where they are drawn. */
export type Hold = "pointer" | "focus" | "sheet" | "list";

/** Finished shows this many cards; the rest are under "Earlier tasks". */
export const FINISHED_SHOWN = 4;

const EMPTY: Record<Column, SessionId[]> = { needs: [], working: [], finished: [] };

export class Columns {
  /** Card ids in the order each column draws them. */
  private shown = $state<Record<Column, SessionId[]>>(structuredClone(EMPTY));
  private byId = $state.raw(new Map<SessionId, Card>());
  private holds = $state(new Set<Hold>());

  /** Takes the cards as they are now. New cards appear at once; a card that changed column settles in place. */
  update(cards: readonly Card[]): void {
    const next = new Map(cards.map((c) => [c.id, c]));
    const shown = structuredClone($state.snapshot(this.shown));
    for (const column of Object.keys(shown) as Column[]) shown[column] = shown[column].filter((id) => next.has(id));
    const known = new Set(Object.values(shown).flat());
    for (const card of cards) if (!known.has(card.id)) place(shown, card);
    this.shown = shown;
    this.byId = next;
    if (this.holds.size === 0) this.tidy();
  }

  /** The cards drawn in `column`, in order; Finished only its newest few. */
  drawn(column: Column): Card[] {
    const ids = column === "finished" ? this.shown.finished.slice(0, FINISHED_SHOWN) : this.shown[column];
    return ids.flatMap((id) => this.byId.get(id) ?? []);
  }

  /** How many cards truly belong in `column`, wherever they are drawn. */
  count(column: Column): number {
    let n = 0;
    for (const card of this.byId.values()) if (card.column === column) n += 1;
    return n;
  }

  /** How many cards are on the board. */
  get size(): number {
    return this.byId.size;
  }

  /** Whether `id` is drawn outside its true column: it moves there when the board is next left. */
  settled(id: SessionId): Column | null {
    const card = this.byId.get(id);
    if (!card) return null;
    return this.shown[card.column].includes(id) ? null : card.column;
  }

  /**
   * Something starts or stops keeping the board in use. Letting go tidies
   * (unless the pointer is still over the board); returns the cards that moved.
   */
  hold(what: Hold, on: boolean): Card[] {
    if (this.holds.has(what) === on) return [];
    const holds = new Set(this.holds);
    if (on) holds.add(what);
    else holds.delete(what);
    this.holds = holds;
    return on ? [] : this.tidy();
  }

  /**
   * Draws every settled card in its true column (at the end; Finished at the
   * top) and puts Needs you in the order of the "needs you" list. Never while
   * the pointer is over the board: a card must not move under it. Returns
   * the cards that moved.
   */
  tidy(): Card[] {
    if (this.holds.has("pointer")) return [];
    const shown = structuredClone($state.snapshot(this.shown));
    const moved: Card[] = [];
    for (const column of Object.keys(shown) as Column[]) {
      for (const id of shown[column]) {
        const card = this.byId.get(id);
        if (card && card.column !== column) moved.push(card);
      }
    }
    const going = new Set(moved.map((c) => c.id));
    for (const column of Object.keys(shown) as Column[]) shown[column] = shown[column].filter((id) => !going.has(id));
    for (const card of moved) place(shown, card);
    const rank = (id: SessionId) => {
      const needs = this.byId.get(id)?.needs;
      return needs ? NEEDS_ORDER[needs] : 0;
    };
    const sorted = [...shown.needs].sort((a, b) => rank(a) - rank(b));
    const reordered = sorted.some((id, i) => id !== shown.needs[i]);
    shown.needs = sorted;
    if (moved.length > 0 || reordered) this.shown = shown;
    return moved;
  }
}

/** A card arriving in its column: at the end, or at the top of Finished, newest first. */
function place(shown: Record<Column, SessionId[]>, card: Card): void {
  if (card.column === "finished") shown.finished.unshift(card.id);
  else shown[card.column].push(card.id);
}
