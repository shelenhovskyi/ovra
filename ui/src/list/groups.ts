// The list's groups (docs/specs/redesign-list.md, track L): a warm "Needs
// you" group at the top, the other tasks below in a stable order, each
// task's parts folded unless one needs the person, and kept or discarded
// tasks older than a day handed to Earlier tasks. Pure: `List.svelte` draws
// what this returns.

import type { Rules } from "../home/archive";
import { due, type Finished } from "../home/archive";
import { type Card, NEEDS_ORDER } from "../home/cards";
import type { Word } from "../kit/status";
import type { SessionId } from "../lib/protocol";

/** The words of a task or part that waits for the person. */
const NEED_WORDS: ReadonlySet<Word> = new Set([
  "asks-you",
  "wants-approval",
  "ready-for-review",
  "check-failed",
  "setup-failed",
]);

/** Which group each task is drawn in, and the order within it. */
export type Arrangement = { needs: SessionId[]; other: SessionId[] };

/** One row under a task: a part, or "N more parts" standing for the folded ones. */
export type PartRow =
  | { kind: "part"; id: SessionId; name: string; word: Word; needs: boolean }
  | { kind: "more"; id: SessionId; count: number; word: Word }
  | { kind: "ready"; id: SessionId; count: number };

/**
 * Where each task goes. Fresh (`held` null): tasks that wait for the person
 * in the order of the "needs you" list, the rest in the order they came.
 * Held (the person is in the list): every known task stays where it was
 * drawn, so no row moves under the pointer or the keyboard; new tasks join
 * their true group at its end. `open`: the open task, where it was drawn; it
 * stays there while fresh.
 */
export function arrange(cards: readonly Card[], held: Arrangement | null, open: Place | null = null): Arrangement {
  const ids = new Set(cards.map((c) => c.id));
  if (held) {
    const needs = held.needs.filter((id) => ids.has(id));
    const other = held.other.filter((id) => ids.has(id));
    const known = new Set([...needs, ...other]);
    for (const card of cards) if (!known.has(card.id)) (card.needs ? needs : other).push(card.id);
    return { needs, other };
  }
  const waiting = cards
    .map((card, at) => ({ card, at }))
    .filter(({ card }) => card.needs !== null)
    .sort((a, b) => rank(a.card) - rank(b.card) || a.at - b.at)
    .map(({ card }) => card.id);
  const fresh = { needs: waiting, other: cards.filter((c) => c.needs === null).map((c) => c.id) };
  return open ? settle(fresh, open) : fresh;
}

/** Where a task was drawn: its group and its place in it. */
export type Place = { id: SessionId; group: keyof Arrangement; at: number };

/** Where `id` is in `drawn`; null when it is not there. */
export function placeOf(drawn: Arrangement | null, id: SessionId): Place | null {
  if (!drawn) return null;
  for (const group of ["needs", "other"] as const) {
    const at = drawn[group].indexOf(id);
    if (at >= 0) return { id, group, at };
  }
  return null;
}

/**
 * `fresh` with the open task left where it was drawn: a task the person
 * decided, or that changed while they look at it, settles in place and moves
 * only once they leave it.
 */
function settle(fresh: Arrangement, open: Place): Arrangement {
  if (!fresh.needs.includes(open.id) && !fresh.other.includes(open.id)) return fresh;
  const needs = fresh.needs.filter((t) => t !== open.id);
  const other = fresh.other.filter((t) => t !== open.id);
  const into = open.group === "needs" ? needs : other;
  into.splice(Math.min(open.at, into.length), 0, open.id);
  return { needs, other };
}

function rank(card: Card): number {
  return card.needs ? NEEDS_ORDER[card.needs] : 0;
}

/**
 * `next` with every card that did not change replaced by the one drawn
 * before, so only the rows of cards that changed update: each step of an
 * agent makes new cards for every task.
 */
export function keepSame(before: ReadonlyMap<SessionId, Card>, next: Card[]): Card[] {
  return next.map((card) => {
    const old = before.get(card.id);
    return old && same(old, card) ? old : card;
  });
}

function same(a: Card, b: Card): boolean {
  return (
    a.follows === b.follows &&
    a.after === b.after &&
    a.title === b.title &&
    a.word === b.word &&
    a.needs === b.needs &&
    a.line === b.line &&
    a.since === b.since &&
    a.column === b.column &&
    a.full === b.full &&
    a.repos.length === b.repos.length &&
    a.repos.every((repo, i) => repo === b.repos[i]) &&
    a.parts.length === b.parts.length &&
    a.parts.every((p, i) => {
      const q = b.parts[i];
      return q !== undefined && p.id === q.id && p.name === q.name && p.word === q.word;
    })
  );
}

/**
 * The part rows under `card`. All of them while the task or one of its parts
 * is open; otherwise only the parts that wait for the person (one "N parts
 * ready" row when they are all just ready), and one "N more parts" row for
 * the rest.
 */
export function partRows(card: Card, selected: SessionId | "coordinator"): PartRow[] {
  const rows: PartRow[] = card.parts.map((p) => ({ kind: "part", ...p, needs: NEED_WORDS.has(p.word) }));
  if (selected === card.id || card.parts.some((p) => p.id === selected)) return rows;
  const waiting = rows.filter((r) => r.kind === "part" && r.needs);
  const more = rows.length - waiting.length;
  // Several parts that are all just ready say so once: one line, not a row each that reads the same.
  const ready = waiting.length > 1 && waiting.every((r) => r.kind === "part" && r.word === "ready-for-review");
  const shown: PartRow[] = ready ? [{ kind: "ready", id: card.id, count: waiting.length }] : waiting;
  const folded = card.parts.filter((p) => !NEED_WORDS.has(p.word)).map((p) => p.word);
  return more > 0 ? [...shown, { kind: "more", id: card.id, count: more, word: foldedWord(folded) }] : shown;
}

/** What the "N more parts" row shows for the parts it folds: the liveliest of them (working spins). */
function foldedWord(words: Word[]): Word {
  for (const word of ["working", "queued"] as const) if (words.includes(word)) return word;
  return words[0] ?? "working";
}

/** Whether a task's own word waits for the person: its row is warm. */
export function waits(card: Card): boolean {
  return NEED_WORDS.has(card.word);
}

/**
 * The tasks that go to Earlier tasks: kept or discarded ones finished longer
 * than `rules.afterHours` ago (a day unless Settings > Agents says otherwise).
 * The list keeps every other task, so no count rule applies here.
 */
export function toEarlier(
  cards: readonly Card[],
  at: (id: SessionId) => number | null,
  afterHours: Rules["afterHours"],
  now: number,
): SessionId[] {
  const finished: Finished[] = cards
    .filter((c) => c.column === "finished")
    .map((c) => ({ id: c.id, at: at(c.id), decided: c.word === "kept" || c.word === "discarded" }));
  return due(finished, { afterHours, keep: 0 }, now);
}

/**
 * The groups with each task that follows another one moved right under it
 * (`docs/specs/task-after-task.md`), in the order they came, into that task's
 * group; the rest keep their order. `under` lists the moved ones.
 */
export function nest(
  groups: Arrangement,
  follows: (id: SessionId) => SessionId | null,
): Arrangement & { under: Set<SessionId> } {
  const needs = new Set(groups.needs);
  const here = new Set([...groups.needs, ...groups.other]);
  // A follower that needs the person stays in Needs you even when its first task does not.
  const moved = (id: SessionId) => {
    const first = follows(id);
    if (first === null || first === id || !here.has(first) || follows(first) !== null) return false;
    return !needs.has(id) || needs.has(first);
  };
  const all = [...groups.needs, ...groups.other];
  const under = new Set<SessionId>();
  const place = (ids: SessionId[]) =>
    ids.flatMap((id) => {
      if (moved(id)) return [];
      const children = all.filter((child) => moved(child) && follows(child) === id);
      for (const child of children) under.add(child);
      return [id, ...children];
    });
  return { needs: place(groups.needs), other: place(groups.other), under };
}
