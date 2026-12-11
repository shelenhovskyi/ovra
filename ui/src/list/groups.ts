// The list's groups (docs/specs/redesign-list.md, track L): a warm "Needs
// you" group at the top, the other tasks below in a stable order, each
// task with all its parts, and kept or discarded
// tasks older than a day handed to Earlier tasks. Pure: `List.svelte` draws
// what this returns.

import type { Rules } from "../home/archive";
import { due, type Finished } from "../home/archive";
import { type Card, NEEDS_ORDER } from "../home/cards";
import type { Word } from "../kit/status";
import type { ProjectId, SessionId, TaskId } from "../lib/protocol";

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
    a.from?.lead === b.from?.lead &&
    a.from?.title === b.from?.title &&
    a.from?.project === b.from?.project &&
    a.after === b.after &&
    a.title === b.title &&
    a.kind === b.kind &&
    a.steps === b.steps &&
    a.word === b.word &&
    a.needs === b.needs &&
    a.line === b.line &&
    a.since === b.since &&
    a.column === b.column &&
    a.repos.length === b.repos.length &&
    a.repos.every((repo, i) => repo === b.repos[i]) &&
    a.parts.length === b.parts.length &&
    a.parts.every((p, i) => {
      const q = b.parts[i];
      return (
        q !== undefined &&
        p.id === q.id &&
        p.name === q.name &&
        p.word === q.word &&
        p.why === q.why &&
        p.elsewhere === q.elsewhere
      );
    })
  );
}

/** Whether a task's own word waits for the person: its row is warm. */
export function waits(card: Card): boolean {
  return NEED_WORDS.has(card.word);
}

/** The words of a finished task that waits for nothing; a failed one stays a row. */
export const DONE_WORDS: ReadonlySet<Word> = new Set(["kept", "discarded", "no-changes", "stopped"]);

/**
 * The tasks that go to Earlier tasks: finished ones that need nothing from
 * the person, finished longer than `afterHours` ago (a day unless Settings >
 * Agents says otherwise). Kept, discarded, no changes and stopped all go
 * (owner, 2026-12-07: the others piled up); a failed one once its last reply
 * was seen; none while it has replies the person has not seen.
 */
export function toEarlier(
  cards: readonly Card[],
  at: (id: SessionId) => number | null,
  afterHours: Rules["afterHours"],
  now: number,
  fresh: (id: SessionId) => boolean = () => false,
): SessionId[] {
  const settled = (c: Card) => c.needs === null && !fresh(c.id) && (DONE_WORDS.has(c.word) || c.word === "failed");
  const finished: Finished[] = cards
    .filter((c) => c.column === "finished")
    .map((c) => ({ id: c.id, at: at(c.id), decided: settled(c) }));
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

/**
 * The tasks of a block that go into its "N done" row (owner, 2026-12-06,
 * variant A): finished ones that wait for nothing, in the order drawn. Not
 * the open task, nor one a live task follows (it stays the follower's
 * anchor). Held (`was` not null): only those already folded, so a task that
 * finishes while the person is in the list stays a row until they leave. One
 * alone folds too (owner, 2026-12-07): finished rows never pile up.
 */
export function foldDone(
  cards: readonly Card[],
  open: SessionId | null,
  was: ReadonlySet<SessionId> | null,
  /** Replies or work the person has not seen: such a task stays out of the fold until they did. */
  fresh: (id: SessionId) => boolean = () => false,
): SessionId[] {
  const done = (c: Card) => c.needs === null && DONE_WORDS.has(c.word) && !fresh(c.id);
  const anchors = new Set(cards.filter((c) => !done(c) && c.follows !== null).map((c) => c.follows));
  return cards
    .filter((c) => done(c) && c.id !== open && !anchors.has(c.id) && (was === null || was.has(c.id)))
    .map((c) => c.id);
}

/**
 * Each project's cards with every task an agent started for a task of
 * another project (`start_task`, `docs/specs/tasks-in-other-projects.md`)
 * drawn twice (owner's rail design, R1 and R6): as a branch of the task it
 * serves, marked with the project it runs in (`elsewhere`), and in its own
 * project as an ordinary task whose `from` says where it came from. One
 * whose task is not drawn stays only in its own project. `name` names a
 * project, `taskOf` a card's task.
 */
export function underServed(
  blocks: ReadonlyMap<ProjectId, Card[]>,
  name: (project: ProjectId) => string,
  taskOf: (id: SessionId) => TaskId | null,
): Map<ProjectId, Card[]> {
  const out = new Map([...blocks].map(([id, list]) => [id, [...list]]));
  for (const [from, list] of blocks) {
    for (const card of list) {
      const serves = card.serves;
      if (!serves || serves.project === from) continue;
      const into = out.get(serves.project);
      const at = into?.findIndex((c) => !c.serves && taskOf(c.id) === serves.task) ?? -1;
      const lead = at >= 0 ? into?.[at] : undefined;
      if (!into || !lead) continue;
      into[at] = {
        ...lead,
        parts: [...lead.parts, { id: card.id, name: card.title, word: card.word, elsewhere: from }],
      };
      out.set(
        from,
        (out.get(from) ?? []).map((c) =>
          c.id === card.id ? { ...c, from: { project: name(serves.project), lead: lead.id, title: lead.title } } : c,
        ),
      );
    }
  }
  return out;
}
