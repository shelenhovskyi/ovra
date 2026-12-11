// How the Coordinator words a report of the tasks it started
// (docs/specs/coordinator-lead.md): one line that says what came of them, then
// the tasks in groups, what needs the person first. Pure: titles are passed in.

import { plainError } from "../kit/plain-error";
import type { Word } from "../kit/status";
import type { CoordinatorEntry, Outcome, ReportItem, ReviewState, SessionId } from "../lib/protocol";

type Group = "needs" | "failed" | "done";

type Row = { item: ReportItem; group: Group; key: Word };

export type ReportView = {
  /** The first line: '"Fix the login" is done.' or "3 tasks: 1 needs you, 2 done." */
  lead: string;
  /** One row per task, needs-you first, then failed, then done. */
  rows: Row[];
  /** The tasks still working, by their leads. */
  working: SessionId[];
};

const ORDER: Group[] = ["needs", "failed", "done"];

function groupOf(outcome: Outcome): Group {
  if (outcome.state === "failed") return "failed";
  // A reply to the person's words is news, not a wait: its line stays.
  return outcome.state === "done" || outcome.state === "replied" ? "done" : "needs";
}

/**
 * The row's word, as the task list says it (`kit/status.ts` `word`): a task
 * that failed is Failed there, its row says why; one with nothing to decide
 * is Kept, Discarded or Nothing to review by what the person did with its changes.
 */
function outcomeWord(outcome: Outcome): Word {
  switch (outcome.state) {
    case "approval":
      return "wants-approval";
    case "question":
      return "asks-you";
    case "review":
      return "ready-for-review";
    case "failed":
      return "failed";
    case "replied":
      return "working";
    case "done":
      return doneWord(outcome.decided);
  }
}

function doneWord(decided: ReviewState | undefined): Word {
  switch (decided) {
    case "approved":
    case "partly_approved":
      return "kept";
    case "rejected":
      return "discarded";
    case "open":
    case "published":
      return "ready-for-review";
    case undefined:
      return "no-changes";
  }
}

/** What one task came to, as a sentence. */
function alone(title: string, outcome: Outcome): string {
  switch (outcome.state) {
    case "approval":
      return `"${title}" needs you: it wants an approval.`;
    case "question":
      return `"${title}" needs you: it asks you something.`;
    case "review":
      return `"${title}" is ready for review.`;
    case "failed":
      return outcome.retried ? `"${title}" failed again after I retried it.` : `"${title}" failed.`;
    case "replied":
      return `"${title}" answered you.`;
    case "done":
      return `"${title}" is done.`;
  }
}

function counts(groups: Record<Group, number>): string {
  const parts: string[] = [];
  if (groups.needs) parts.push(`${groups.needs} need${groups.needs === 1 ? "s" : ""} you`);
  if (groups.failed) parts.push(`${groups.failed} failed`);
  if (groups.done) parts.push(`${groups.done} done`);
  return parts.join(", ");
}

/**
 * The rows each report shows on the Coordinator page, by entry id: one row per
 * task across the conversation, in the latest report that names it. A task
 * that needs the person is left out: the rows of what waits, at the
 * conversation's end, show what it needs now, and say nothing once it no
 * longer does. A task whose Started line is right above, with nothing said
 * between, is left out too, unless it names files it put into the project
 * or hangs under the Coordinator's words after it (`footed`):
 * that line already shows its word now, and the
 * same title twice reads as two tasks. A report left with no rows is not
 * shown.
 */
export function shownReports(
  entries: readonly CoordinatorEntry[],
  footed: ReadonlySet<number> | true = new Set(),
): Map<number, ReportItem[]> {
  const above = startedAbove(entries);
  const later = new Set<SessionId>();
  const out = new Map<number, ReportItem[]>();
  for (let n = entries.length - 1; n >= 0; n--) {
    const entry = entries[n];
    if (entry?.kind !== "report") continue;
    // Hung under the Coordinator's words after it, a task's line no longer sits right under its Started line.
    const shown = footed === true || footed.has(entry.id) ? undefined : above.get(entry.id);
    const rows = entry.items.filter(
      (i) => groupOf(i.outcome) !== "needs" && !later.has(i.session) && !(shown?.has(i.session) && !i.kept?.length),
    );
    for (const i of entry.items) later.add(i.session);
    if (rows.length > 0) out.set(entry.id, rows);
  }
  return out;
}

/**
 * The tasks whose Started line sits right above each report, by entry id: their
 * row there shows no title again, only what they put into the project. A line
 * passed on to a running task names it the same way: its lead's answer is not
 * a second line of the same task (owner, 2026-12-10).
 */
export function startedAbove(entries: readonly CoordinatorEntry[]): Map<number, Set<SessionId>> {
  const above = new Map<number, Set<SessionId>>();
  let started = new Set<SessionId>();
  for (const entry of entries) {
    if (entry.kind === "started" || entry.kind === "forwarded") started.add(entry.session);
    else if (entry.kind === "report") above.set(entry.id, new Set(started));
    else started = new Set();
  }
  return above;
}

export function reportView(
  items: readonly ReportItem[],
  working: readonly SessionId[],
  title: (session: SessionId) => string,
): ReportView {
  const rows = items
    .map((item) => ({ item, group: groupOf(item.outcome), key: outcomeWord(item.outcome) }))
    .sort((a, b) => ORDER.indexOf(a.group) - ORDER.indexOf(b.group));
  const tally: Record<Group, number> = { needs: 0, failed: 0, done: 0 };
  for (const row of rows) tally[row.group]++;
  const first = rows[0];
  let lead =
    rows.length === 1 && first
      ? alone(title(first.item.session), first.item.outcome)
      : `${rows.length} tasks: ${counts(tally)}.`;
  // A task with a row (a lead that answered while its parts work) is not named again as still working.
  const still = working.filter((s) => !items.some((i) => i.session === s));
  if (still.length > 0) lead += ` ${still.length} still working.`;
  return { lead, rows, working: still };
}

/**
 * What came of the tasks the reports from `since` to `until` (ms) name, for "While you were away": each task once,
 * as its latest report says: done, failed and ready to look at (round 13: what turned ready is news too). An approval
 * or a question is the rows of what waits, under this line, as it waits now: a count of old reports would say
 * "4 need you" over one row. A task that brought an answer stays in place, under the Coordinator's retelling of it.
 */
export function sinceItems(entries: readonly CoordinatorEntry[], since: number, until = Infinity): ReportItem[] {
  const latest = new Map<SessionId, ReportItem>();
  for (const entry of entries) {
    if (entry.kind !== "report" || entry.at_ms < since || entry.at_ms > until) continue;
    for (const item of entry.items) {
      latest.delete(item.session);
      latest.set(item.session, item);
    }
  }
  return [...latest.values()]
    .filter((item) => item.outcome.state !== "approval" && item.outcome.state !== "question" && !item.answer)
    .sort((a, b) => ORDER.indexOf(groupOf(a.outcome)) - ORDER.indexOf(groupOf(b.outcome)));
}

/**
 * The reports' rows without those the away block sums up: a task the block names is said there once, not again
 * in the reports written while the person was away (round 13, 3A). A report left with no row is gone.
 */
export function withoutAway(
  rows: ReadonlyMap<number, ReportItem[]>,
  entries: readonly CoordinatorEntry[],
  away: { from: number; to: number; done: readonly ReportItem[] } | null,
): ReadonlyMap<number, ReportItem[]> {
  if (!away || away.done.length === 0) return rows;
  const named = new Set(away.done.map((i) => i.session));
  const during = new Set(
    entries.filter((e) => e.kind === "report" && e.at_ms >= away.from && e.at_ms <= away.to).map((e) => e.id),
  );
  const out = new Map<number, ReportItem[]>();
  for (const [id, items] of rows) {
    const kept = during.has(id) ? items.filter((i) => !named.has(i.session)) : items;
    if (kept.length > 0) out.set(id, kept);
  }
  return out;
}

/**
 * The one line under a task in the away block: why it failed, in plain words. What a task that settled otherwise
 * came to, the Coordinator says in its own words in place (`coordinator-follow.md`): an agent's last sentence
 * means little on its own ("No separate commit was needed.").
 */
export function awayLine(item: ReportItem): string | null {
  if (item.outcome.state !== "failed") return null;
  return plainError(item.outcome.message || item.text || "") || null;
}

const FAILED = new Set<Word>(["failed", "check-failed", "setup-failed"]);

/** The one next step in the away block: what needs the person now, else a failed task, else one to look at. */
export type AwayNext = { kind: "needs"; label: string } | { kind: "open" | "look"; label: string; session: SessionId };

/**
 * The single most useful press after a break (round 13, 3A): what needs the person now first, then the first task
 * that failed, then the first ready for review (Look, where Keep is one press). `now` is each task's word as it is
 * now: a task kept since says nothing more. Null when nothing is left to do.
 */
export function awayNext(
  done: readonly ReportItem[],
  needsYou: boolean,
  now: (item: ReportItem) => Word,
): AwayNext | null {
  if (needsYou) return { kind: "needs", label: "What needs you" };
  const failed = done.find((item) => FAILED.has(now(item)));
  if (failed) return { kind: "open", label: "Open the failed task", session: failed.session };
  const ready = done.find((item) => now(item) === "ready-for-review");
  return ready ? { kind: "look", label: "Look", session: ready.session } : null;
}

/** The row word of a report item, as the task list says it. */
export function itemWord(item: ReportItem): Word {
  return outcomeWord(item.outcome);
}

/**
 * What a kept task put into the project, by Ovra's own record, as a count:
 * "3 files now in the project." The files are in the task's Changes; a list
 * of them in every report reads as noise.
 */
export function keptWords(files: readonly string[] | undefined): string | null {
  if (!files || files.length === 0) return null;
  return `${files.length} file${files.length === 1 ? "" : "s"} now in the project.`;
}

/** Lines the conversation draws nothing for: a report before them still hangs under the words that follow. */
const UNSEEN = new Set<CoordinatorEntry["kind"]>(["applied", "lesson", "reacted", "edited", "proposed", "needs_acts"]);

/**
 * The reports whose tasks hang under the Coordinator's words that follow them, by the reply's entry id
 * (owner, 2026-12-09): the Coordinator retells what came of the tasks, and each task is a footnote line
 * under its words that opens the task's own conversation at its report. A report with nothing said after
 * it yet keeps its place.
 */
export function footnotes(
  entries: readonly CoordinatorEntry[],
  shown: ReadonlyMap<number, unknown>,
): Map<number, number[]> {
  const out = new Map<number, number[]>();
  let waiting: number[] = [];
  for (const entry of entries) {
    if (entry.kind === "report") {
      if (shown.has(entry.id)) waiting.push(entry.id);
    } else if (entry.kind === "reply") {
      if (waiting.length > 0) out.set(entry.id, waiting);
      waiting = [];
    } else if (!UNSEEN.has(entry.kind)) waiting = [];
  }
  return out;
}

/** A task the Coordinator's words name, as a line under them: it opens the task at its latest report before them. */
export type NamedFoot = { session: SessionId; at_ms?: number };

/**
 * The tasks each reply names by title in quotes that no line under it shows yet, by the reply's entry id
 * (owner, 2026-12-10): the Coordinator says what came of a task in general words, and the details are a
 * line away, in the task's own conversation at its latest report. `sessionOf` maps a title to its task;
 * `under` gives the tasks the reply's footnoted reports already show.
 */
export function namedFeet(
  entries: readonly CoordinatorEntry[],
  sessionOf: ReadonlyMap<string, SessionId>,
  titlesIn: (text: string) => string[],
  under: (reply: number) => ReadonlySet<SessionId>,
): Map<number, NamedFoot[]> {
  const out = new Map<number, NamedFoot[]>();
  const reported = new Map<SessionId, number>();
  for (const entry of entries) {
    if (entry.kind === "report") {
      for (const item of entry.items) reported.set(item.session, entry.at_ms);
    } else if (entry.kind === "reply") {
      const shown = under(entry.id);
      const feet: NamedFoot[] = [];
      for (const title of titlesIn(entry.text)) {
        const session = sessionOf.get(title);
        if (session === undefined || shown.has(session) || feet.some((f) => f.session === session)) continue;
        const at_ms = reported.get(session);
        feet.push(at_ms === undefined ? { session } : { session, at_ms });
      }
      if (feet.length > 0) out.set(entry.id, feet);
    }
  }
  return out;
}
