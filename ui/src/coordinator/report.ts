// How the Coordinator words a report of the tasks it started
// (docs/specs/coordinator-lead.md): one line that says what came of them, then
// the tasks in groups, what needs the person first. Pure: titles are passed in.

import type { CoordinatorEntry, Outcome, ReportItem, ReviewState, SessionId } from "../lib/protocol";

type Group = "needs" | "failed" | "done";

type Row = { item: ReportItem; group: Group; word: string };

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
  return outcome.state === "done" ? "done" : "needs";
}

/**
 * The row's word, as the task list says it (`kit/status.ts` `word`): a task
 * that failed is Stopped there, its row says why; one with nothing to decide
 * is Kept, Discarded or No changes by what the person did with its changes.
 */
function wordOf(outcome: Outcome): string {
  switch (outcome.state) {
    case "approval":
      return "Wants approval";
    case "question":
      return "Asks you";
    case "review":
      return "Ready for review";
    case "failed":
      return "Stopped";
    case "done":
      return doneWord(outcome.decided);
  }
}

function doneWord(decided: ReviewState | undefined): string {
  switch (decided) {
    case "approved":
    case "partly_approved":
      return "Kept";
    case "rejected":
      return "Discarded";
    case "open":
    case "published":
      return "Ready for review";
    case undefined:
      return "No changes";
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
      return outcome.retried
        ? `"${title}" stopped: it failed again after I retried it.`
        : `"${title}" stopped: it failed.`;
    case "done":
      return `"${title}" is done.`;
  }
}

function counts(groups: Record<Group, number>): string {
  const parts: string[] = [];
  if (groups.needs) parts.push(`${groups.needs} need${groups.needs === 1 ? "s" : ""} you`);
  if (groups.failed) parts.push(`${groups.failed} stopped`);
  if (groups.done) parts.push(`${groups.done} done`);
  return parts.join(", ");
}

/**
 * Whether a report only says that its tasks need the person while the rows of
 * what waits, at the conversation's end, say it already (`live`: their leads).
 * Such a report shows again once nothing of it waits.
 */
export function repeatsWaits(items: readonly ReportItem[], live: ReadonlySet<SessionId>): boolean {
  return items.length > 0 && items.every((i) => groupOf(i.outcome) === "needs" && live.has(i.session));
}

export function reportView(
  items: readonly ReportItem[],
  working: readonly SessionId[],
  title: (session: SessionId) => string,
): ReportView {
  const rows = items
    .map((item) => ({ item, group: groupOf(item.outcome), word: wordOf(item.outcome) }))
    .sort((a, b) => ORDER.indexOf(a.group) - ORDER.indexOf(b.group));
  const tally: Record<Group, number> = { needs: 0, failed: 0, done: 0 };
  for (const row of rows) tally[row.group]++;
  const first = rows[0];
  let lead =
    rows.length === 1 && first
      ? alone(title(first.item.session), first.item.outcome)
      : `${rows.length} tasks: ${counts(tally)}.`;
  if (working.length > 0) lead += ` ${working.length} still working.`;
  return { lead, rows, working: [...working] };
}

/** What the reports since `since` (ms) came to, for "While you were away": "2 done, 1 stopped"; null for none. */
export function sinceWords(entries: readonly CoordinatorEntry[], since: number): string | null {
  const tally: Record<Group, number> = { needs: 0, failed: 0, done: 0 };
  let any = false;
  for (const entry of entries) {
    if (entry.kind !== "report" || entry.at_ms < since) continue;
    for (const item of entry.items) {
      tally[groupOf(item.outcome)]++;
      any = true;
    }
  }
  return any ? counts(tally) : null;
}
