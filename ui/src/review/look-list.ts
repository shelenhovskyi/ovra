// What waits to be looked at (owner, 2026-12-08, the casual review): tasks
// whose changes wait for Keep, then tasks Ovra kept on its own that the
// person has not seen yet. One entry per task, by its lead. The Look window
// (`LookModal`) walks this list; the Needs you list, the task list's eye and
// the card at the end of a task's conversation all read it. Pure.

import type { ReviewItem, SessionId, ShotInfo } from "../lib/protocol";
import type { Need } from "../needs/queue";

/** `waits`: its changes wait for Keep; `kept`: Ovra kept them on its own and the person has not seen them. */
export type LookKind = "waits" | "kept";

export type LookEntry = {
  /** The task's lead: its sheet and its review open on it. */
  lead: SessionId;
  kind: LookKind;
  item: ReviewItem;
  /** Since when it waits or was kept, ms since the Unix epoch; null when nobody knows. */
  since: number | null;
  /** The rounds Ovra kept on its own that this entry stands for (each part's, in a split task). */
  rounds: string[];
};

/** A task kept on its own longer ago than this counts as seen: nobody looks back at last week's work here. */
export const KEPT_FOR_MS = 2 * 24 * 60 * 60 * 1000;

/** What identifies one round of a task's work: a new round after Undo or more work is new to look at. */
export function seenKey(item: ReviewItem): string {
  return `${item.id}:${item.ready_ms ?? 0}`;
}

export type LookSource = {
  /** The one Needs you list (`needs/live.svelte.ts`). */
  needs: readonly Need[];
  /** Each session's newest review item. */
  reviews: Iterable<ReviewItem>;
  /** The lead of a session's task: its coordinator for a part, else itself. */
  leadOf: (session: SessionId) => SessionId;
  /** Sessions the person closed. */
  hidden: ReadonlySet<SessionId>;
  /** Rounds the person looked at already (`seenKey`). */
  seen: ReadonlySet<string>;
  now: number;
};

/** The tasks to look at: those that wait first, in the Needs you order, then those kept on their own, newest first. */
export function lookList(source: LookSource): LookEntry[] {
  const out: LookEntry[] = [];
  const leads = new Set<SessionId>();
  for (const need of source.needs) {
    if (need.what !== "review" || leads.has(need.lead)) continue;
    leads.add(need.lead);
    out.push({ lead: need.lead, kind: "waits", item: need.review, since: need.since, rounds: [] });
  }
  const kept = new Map<SessionId, LookEntry>();
  for (const item of source.reviews) {
    if (!item.auto_kept || item.state !== "approved") continue;
    const lead = source.leadOf(item.session);
    if (leads.has(lead) || source.hidden.has(item.session) || source.hidden.has(lead)) continue;
    if (source.seen.has(seenKey(item))) continue;
    const since = item.ready_ms ?? null;
    if (since === null || source.now - since > KEPT_FOR_MS) continue;
    // A split task's parts are one entry: one look sees them all.
    const entry = kept.get(lead);
    if (!entry) kept.set(lead, { lead, kind: "kept", item, since, rounds: [seenKey(item)] });
    else {
      entry.rounds.push(seenKey(item));
      if (since > (entry.since ?? 0)) Object.assign(entry, { item, since });
    }
  }
  return [...out, ...[...kept.values()].sort((a, b) => (b.since ?? 0) - (a.since ?? 0))];
}

const LIST = /^([-*•]|\d+[.)])\s+/;

/** The points of a Markdown list in `text`, each without its mark. */
function listed(text: string | null): string[] {
  return (text ?? "")
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => LIST.test(l))
    .map((l) => l.replace(LIST, ""))
    .filter((l) => l);
}

/**
 * What the agent did, as two to four short points: the list in its own
 * summary (`raw`) when it wrote one, else the sentences of what it says it
 * did (`done`). A long answer keeps its first points; the conversation has
 * the rest.
 */
export function donePoints(done: string | null, raw: string | null = null, max = 4): string[] {
  const own = listed(raw);
  if (own.length > 1) return own.slice(0, max);
  if (!done?.trim()) return [];
  const inDone = listed(done);
  if (inDone.length > 0) return inDone.slice(0, max);
  const prose = done
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l && !l.startsWith("#"))
    .join(" ");
  return prose
    .split(/(?<=[.!?])\s+(?=[\p{Lu}0-9`*"(])/u)
    .map((s) => s.trim())
    .filter((s) => s)
    .slice(0, max);
}

/**
 * A point's short lead ("Dependencies: freezed 4.0.3, …"), shown quieter
 * than the rest, so a list of points reads by its leads; null when the point
 * has none. Bold marks around it are dropped.
 */
export function pointLead(point: string): { lead: string; rest: string } | null {
  const m = /^(?:\*\*|__)?([\p{L}][\p{L}\p{N} /&+-]{0,23}?)(?:\*\*|__)?\s*:(?:\*\*|__)?\s+(\S[\s\S]*)$/u.exec(
    point.trim(),
  );
  return m?.[1] && m[2] ? { lead: m[1], rest: m[2] } : null;
}

/** The pictures that show the work: the first the agent took (before) and its last (after); one alone is "after". */
export function shotPair(shots: readonly ShotInfo[]): { before: ShotInfo | null; after: ShotInfo | null } {
  const after = shots.at(-1) ?? null;
  const before = shots.length > 1 ? (shots[0] ?? null) : null;
  return { before, after };
}
