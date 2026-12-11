// The one list of what waits for the person (ADR 0022): every approval,
// question, failed thing and result ready for review, in that order, oldest
// first within a kind. The top bar, the window title and the phone count the
// tasks something waits in (`waitingTasks`), as many as the list's rows (one
// per task, `perTask`). Pure: the stores are read by the caller and passed in.

import { stillWorks } from "../agents/status";
import type { NavigationAsk } from "../browser/browser.svelte";
import type { Needs } from "../kit/status";
import type {
  BoardEntry,
  PermissionId,
  PermissionRequest,
  ReviewItem,
  SessionId,
  SessionInfo,
  Task,
  TaskId,
  Worker,
} from "../lib/protocol";

/** What the list reads of a task: who leads it and its parts' setup. */
type TaskShape = Pick<Task, "id" | "coordinator"> & { workers: Pick<Worker, "session" | "setup" | "name">[] };

/** What one entry is, inside its kind. */
type What =
  /** A tool call, a push, a key or a helper agent: a permission request. */
  | { what: "tool"; request: PermissionRequest }
  /** The agent's browser wants to open another site. */
  | { what: "site"; ask: NavigationAsk }
  /**
   * A part's (or the coordinator's) question to the person, on the task's board. It is answered in
   * the task's own footer, so `session` is the lead; `asker` is the part that asked and stands still
   * until the answer comes, for its own word.
   */
  | { what: "question"; entry: BoardEntry; asker?: SessionId }
  /** A plan first session finished its plan: it waits for Approve plan. */
  | { what: "plan" }
  /** The account the agent runs with is signed out. */
  | { what: "signed-out"; message: string }
  /** The task's agent failed. */
  | { what: "failed"; message: string }
  /**
   * A part's copy could not be set up: it waits for Retry or Start anyway. `allow`: its setup steps are new
   * to the project or changed, and wait for the person's Allow (an approval, not a failure).
   */
  | { what: "setup"; message: string; allow: boolean }
  /** The project's check before review failed. */
  | { what: "check"; review: ReviewItem }
  /** A check of the pull request the changes became failed. */
  | { what: "pr-check"; review: ReviewItem }
  /** Changes wait for Keep or Discard. */
  | { what: "review"; review: ReviewItem };

export type Need = What & {
  /** Stable while the thing waits, unique in the list: `next` and the frozen list go by it. */
  key: string;
  kind: Needs;
  /** The session the task's sheet opens on: its coordinator, or its one agent. */
  lead: SessionId;
  /** The session the entry is about: `lead`, or one of its parts. */
  session: SessionId;
  task: TaskId | null;
  /** Since when it waits, ms since the Unix epoch; null when nobody knows. */
  since: number | null;
};

/** What the list reads; each store passes what it holds. */
export type NeedsSource = {
  /** The sessions the window knows. */
  sessions: readonly SessionInfo[];
  /** Sessions the person closed: nothing of theirs is listed. */
  hidden?: ReadonlySet<SessionId>;
  tasks: readonly TaskShape[];
  reviews: readonly ReviewItem[];
  approvals: readonly PermissionRequest[];
  /** When the window saw each request arrive, for a core that sends no `asked_ms`. */
  arrived?: ReadonlyMap<PermissionId, number>;
  sites?: readonly NavigationAsk[];
  /** Each task's open questions for the person (`TaskBoards.openForPerson`). */
  questions?: ReadonlyMap<TaskId, readonly BoardEntry[]>;
  /** Why a session is signed out (`signedOutError`), for the sessions that are. */
  signedOut?: ReadonlyMap<SessionId, string>;
};

const ORDER: Needs[] = ["approval", "question", "failed", "review"];

/** The key of a permission request's entry; the approval box carries it as `data-need`, for Next. */
export function toolKey(id: PermissionId): string {
  return `tool:${id}`;
}

/** The key of a site request's entry. */
export function siteKey(ask: NavigationAsk): string {
  return `${ask.script ? "script" : "site"}:${ask.page}:${ask.origin}`;
}

/** Everything that waits for the person, in walk order. */
export function needs(source: NeedsSource): Need[] {
  const leads = leadsOf(source.tasks);
  const taskOf = new Map<SessionId, TaskId>();
  for (const task of source.tasks) for (const id of sessionsOf(task)) taskOf.set(id, task.id);
  const out: Need[] = [];
  const add = (kind: Needs, key: string, session: SessionId, since: number | null | undefined, what: What) => {
    if (source.hidden?.has(session)) return;
    const lead = leads.get(session) ?? session;
    out.push({ ...what, key, kind, lead, session, task: taskOf.get(session) ?? null, since: since || null });
  };

  for (const request of source.approvals)
    add("approval", toolKey(request.id), request.session, request.asked_ms || source.arrived?.get(request.id), {
      what: "tool",
      request,
    });
  for (const ask of source.sites ?? []) add("approval", siteKey(ask), ask.session, null, { what: "site", ask });

  for (const task of source.tasks) {
    const lead = task.coordinator ?? task.workers[0]?.session;
    if (!lead) continue;
    for (const entry of source.questions?.get(task.id) ?? []) {
      const by = entry.author;
      const asker = by.kind === "worker" ? task.workers.find((w) => w.name === by.name)?.session : undefined;
      add("question", `question:${task.id}:${entry.id}`, lead, entry.at_ms, {
        what: "question",
        entry,
        ...(asker ? { asker } : {}),
      });
    }
  }
  for (const session of source.sessions)
    if (session.planning && session.status.state === "idle")
      add("question", `plan:${session.id}`, session.id, session.status_since_ms, { what: "plan" });

  const parts = new Map<SessionId, TaskShape["workers"][number]>();
  for (const task of source.tasks) for (const worker of task.workers) parts.set(worker.session, worker);
  for (const session of source.sessions) {
    const signedOut = source.signedOut?.get(session.id);
    const setup = parts.get(session.id)?.setup;
    const since = session.status_since_ms;
    if (signedOut !== undefined)
      add("failed", `signed-out:${session.id}`, session.id, since, { what: "signed-out", message: signedOut });
    else if (setup?.failed && session.status.state === "preparing") {
      const allow = !!setup.allow;
      add(allow ? "approval" : "failed", `setup:${session.id}`, session.id, since, {
        what: "setup",
        message: setup.failed,
        allow,
      });
    }
    // A coordinator's part that failed is the coordinator's to handle; the task failed when its lead did.
    else if (session.status.state === "failed" && (leads.get(session.id) ?? session.id) === session.id)
      add("failed", `failed:${session.id}`, session.id, since, { what: "failed", message: session.status.message });
  }

  // Changes wait for nobody while anything of their task is still at work: the agent may change them again, and a
  // task whose lead or any part still works is Working, never Ready for review (its lead reports when all are done).
  const working = new Set(source.sessions.filter(stillWorks).map((s) => leads.get(s.id) ?? s.id));
  // Nor while its lead waits for the person's answer: the work goes on after it, so it is not ready yet.
  for (const need of out) if (need.what === "question") working.add(need.lead);
  for (const review of source.reviews) {
    const works = working.has(leads.get(review.session) ?? review.session);
    // A failed check is a decision on the same changes (Ask the agent to fix it, Keep anyway): it waits on the
    // same terms, or its card opened onto nothing (the decision bar stands back while the task works).
    if (review.check?.state === "failed" && !review.check.stale && review.state === "open") {
      if (!works) add("failed", `check:${review.id}`, review.session, review.ready_ms, { what: "check", review });
    } else if (review.state === "published" && review.pull_request?.status?.checks.some((c) => c.state === "failed"))
      add("failed", `pr-check:${review.id}`, review.session, review.ready_ms, { what: "pr-check", review });
    else if (waitsForReview(review) && !works)
      add("review", `review:${review.id}`, review.session, review.ready_ms, { what: "review", review });
  }

  // Stable: entries of one kind without a time keep the order they came in.
  return out
    .map((need, at) => ({ need, at }))
    .sort(
      (a, b) =>
        ORDER.indexOf(a.need.kind) - ORDER.indexOf(b.need.kind) ||
        (a.need.since ?? Number.MAX_SAFE_INTEGER) - (b.need.since ?? Number.MAX_SAFE_INTEGER) ||
        a.at - b.at,
    )
    .map(({ need }) => need);
}

/**
 * How many tasks something waits in: the one count (ADR 0022, amended
 * 2026-12-04). A split task whose three parts each ask counts once, as its
 * one row in the list.
 */
export function waitingTasks(list: readonly Need[]): number {
  return new Set(list.map((n) => n.lead)).size;
}

/** A row of the list per task: its first entry in walk order, and the task's other entries. */
export type TaskRow = { row: Row; more: Need[] };

/**
 * The rows still waiting, one per task, each where its task's first row was
 * when the list opened: an answer never moves a task's row (ROUND-3 rule 3).
 */
export function perTask(rows: readonly Row[]): TaskRow[] {
  const out = new Map<SessionId, TaskRow | null>();
  for (const row of rows) {
    const lead = row.need.lead;
    const task = out.get(lead);
    if (!out.has(lead)) out.set(lead, null);
    if (row.settled) continue;
    if (task) task.more.push(row.need);
    else out.set(lead, { row, more: [] });
  }
  return [...out.values()].filter((t): t is TaskRow => t !== null);
}

/**
 * The first kind of `lead`'s task that waits, for its word (`kit/status.ts`
 * `word`); null when nothing of it does. A part's id gives what waits of that
 * part alone, its question to the person too.
 */
export function needsOf(list: readonly Need[], lead: SessionId): Needs | null {
  return needFor(list, lead)?.kind ?? null;
}

/** The first entry `needsOf` goes by: what waits of that task or part, to say what it is. */
export function needFor(list: readonly Need[], lead: SessionId): Need | null {
  return list.find((n) => n.lead === lead || n.session === lead || (n.what === "question" && n.asker === lead)) ?? null;
}

/**
 * The next entry to go to: the first in walk order that is not `seen`. Each
 * entry the walk lands on is added to `seen` by the caller, so a walk visits
 * every entry once and ends (null: "Nothing else needs you.") although new
 * ones may arrive while it runs; those are visited too, once.
 */
export function next(list: readonly Need[], seen: ReadonlySet<string>): Need | null {
  return list.find((n) => !seen.has(n.key)) ?? null;
}

/**
 * `Mod+J` goes task to task (owner, 2026-12-05): the first entry not seen
 * of another task than `from` (the task on screen), else of any.
 */
export function nextTask(list: readonly Need[], seen: ReadonlySet<string>, from: SessionId | null): Need | null {
  return list.find((n) => !seen.has(n.key) && n.lead !== from) ?? next(list, seen);
}

/**
 * `Alt+J` goes part to part inside the task led by `lead`: the first entry
 * of the part after `at` (the part on screen), round to the first; null
 * when nothing else of the task waits.
 */
export function nextPart(list: readonly Need[], lead: SessionId, at: SessionId): Need | null {
  const mine = list.filter((n) => n.lead === lead);
  const parts = [...new Set(mine.map((n) => n.session))];
  if (parts.length === 0 || (parts.length === 1 && parts[0] === at)) return null;
  const here = parts.indexOf(at);
  const part = parts[(here + 1) % parts.length];
  return mine.find((n) => n.session === part) ?? null;
}

/** A row of the open Needs you list: an entry, and whether it was answered since the list opened. */
export type Row = { need: Need; settled: boolean };

/**
 * The open list's rows: what was there when it opened, in that order, each
 * marked settled once it left `live`; entries that arrived since come at the
 * end. Rows never move or go while the list is open (ROUND-3 rule 3).
 */
export function frozen(opened: readonly Need[], live: readonly Need[]): Row[] {
  const now = new Map(live.map((n) => [n.key, n]));
  const was = new Set(opened.map((n) => n.key));
  return [
    ...opened.map((need) => ({ need: now.get(need.key) ?? need, settled: !now.has(need.key) })),
    ...live.filter((n) => !was.has(n.key)).map((need) => ({ need, settled: false })),
  ];
}

/**
 * Open items with one of the agent's files or a changed git hook or config
 * file, and partly approved ones (`Reviews.waiting`).
 */
function waitsForReview(item: ReviewItem): boolean {
  return (
    item.state === "partly_approved" ||
    (item.state === "open" && (item.git_changes.length > 0 || item.files.some((f) => f.by !== "outside")))
  );
}

function sessionsOf(task: TaskShape): SessionId[] {
  return [task.coordinator, ...task.workers.map((w) => w.session)].filter((s): s is SessionId => !!s);
}

/** Each task's sessions to the one its sheet opens on. */
function leadsOf(tasks: readonly TaskShape[]): Map<SessionId, SessionId> {
  const leads = new Map<SessionId, SessionId>();
  for (const task of tasks) {
    const ids = sessionsOf(task);
    const [lead] = ids;
    if (lead) for (const id of ids) leads.set(id, lead);
  }
  return leads;
}
