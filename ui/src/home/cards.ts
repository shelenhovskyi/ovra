// The board's cards (docs/specs/redesign-board.md, 2.3): one card per task,
// read from the sessions, their review items, the pending approvals and the
// task boards' questions to the person. Pure: `columns.svelte.ts` decides
// where a card is drawn, `Card.svelte` draws it.

import type { AgentSessions, SessionRole } from "../agents/sessions.svelte";
import { nowLine } from "../agents/steps";
import { describeTool } from "../approvals/describe";
import type { ApprovalQueue } from "../approvals/queue.svelte";
import type { TaskBoards } from "../board/boards.svelte";
import { itemSummary } from "../inbox/describe";
import { type Needs, WORD, type Word, word } from "../kit/status";
import type {
  AgentCapacity,
  AgentStatus,
  BoardEntry,
  PermissionRequest,
  ProjectId,
  ReviewItem,
  ReviewState,
  SessionId,
  SessionInfo,
  TaskId,
} from "../lib/protocol";
import { type Need, needsOf } from "../needs/queue";

/** The board's three columns, left to right. */
export type Column = "needs" | "working" | "finished";

export const COLUMNS: { key: Column; name: string; empty: string }[] = [
  { key: "needs", name: "Needs you", empty: "Nothing waits for you." },
  { key: "working", name: "Working", empty: "No agent is working." },
  { key: "finished", name: "Finished", empty: "Finished tasks show here." },
];

/** One part of a task: a worker of its Coordinator, or one of several attempts. */
type Part = { id: SessionId; name: string; word: Word };

export type Card = {
  /** The task's session: its Coordinator, or the one agent that does it. */
  id: SessionId;
  title: string;
  word: Word;
  /** What of it waits for the person, if anything. */
  needs: Needs | null;
  /** The second line: what it does now, what it asks, or what came of it. */
  line: string;
  /** Since when it waits (Needs you) or works (Working), ms since the Unix epoch; null when unknown. */
  since: number | null;
  parts: Part[];
  /** Every repository of a task across repositories, the main one first; empty for one. */
  repos: ProjectId[];
  /** The column its state belongs in. */
  column: Column;
  /** It runs with full access: the card says so (ROUND-2 rule 1). */
  full: boolean;
};

/** What the cards are read from; `AgentSessions` and its neighbours give it (`factsOf`). */
export type Facts = {
  /** The project's sessions with each task's parts right after it, closed ones left out (`AgentSessions.shown`). */
  sessions: readonly SessionInfo[];
  roles: ReadonlyMap<SessionId, SessionRole>;
  /** Each session's newest review item. */
  reviews: ReadonlyMap<SessionId, ReviewItem>;
  approvals: readonly PermissionRequest[];
  /** Questions to the person on a task's board that nobody answered yet. */
  questions: (task: TaskId) => readonly BoardEntry[];
  /** Whether a session's changes wait for Keep or Discard. */
  waitsForReview: (id: SessionId) => boolean;
  /** Whether a worker's setup failed and waits for Retry or Start anyway. */
  setupFailed: (id: SessionId) => boolean;
  /** What a session does now, in words (`AgentSessions.status`). */
  label: (id: SessionId) => string;
  /** What of a task waits, as the one "needs you" list says (`needs/queue.ts` `needsOf`); left out, the card works it out. */
  waits?: (lead: SessionId) => Needs | null;
};

/** Where in the list of waiting things each kind comes: the order of the "needs you" list (ADR 0022). */
export const NEEDS_ORDER: Record<Needs, number> = { approval: 0, question: 1, failed: 2, review: 3 };

/** The facts of `project`'s board from the stores the shell mounts. Boards of tasks not watched yet say nothing. */
export function factsOf(
  sessions: AgentSessions,
  approvals: ApprovalQueue,
  boards: TaskBoards,
  project: ProjectId,
  /** The one "needs you" list (`needs/live.svelte.ts`). */
  list: readonly Need[],
): Facts {
  return {
    sessions: sessions.shown(project),
    roles: sessions.roles,
    reviews: sessions.reviews,
    approvals: approvals.pending,
    questions: (task) => boards.openForPerson(task),
    waitsForReview: (id) => sessions.waitsForReview(id),
    setupFailed: (id) => sessions.setupFailed(id),
    label: (id) => sessions.status(id),
    waits: (lead) => needsOf(list, lead),
  };
}

export function cards(facts: Facts): Card[] {
  return groups(facts).map((group) => card(facts, group));
}

/** `3 of 3 agents`: never more than the limit, however many wait in line. */
export function agentsLine(capacity: AgentCapacity): string {
  return `${Math.min(capacity.working, capacity.limit)} of ${capacity.limit} agents`;
}

/** The tasks: each a head session with its parts (a Coordinator's workers, or the attempts at one prompt). */
function groups(facts: Facts): { head: SessionInfo; parts: SessionInfo[] }[] {
  const out: { head: SessionInfo; parts: SessionInfo[] }[] = [];
  const byTask = new Map<string, { head: SessionInfo; parts: SessionInfo[] }>();
  for (const s of facts.sessions) {
    const role = facts.roles.get(s.id);
    const key =
      role?.kind === "worker" && role.coordinator !== null
        ? `c:${role.coordinator}`
        : role?.kind === "worker" && role.attempt
          ? `a:${role.attempt.first}`
          : null;
    const owner = key ? byTask.get(key) : undefined;
    if (owner) {
      owner.parts.push(s);
      continue;
    }
    const group = { head: s, parts: role?.kind === "worker" && role.attempt ? [s] : [] };
    out.push(group);
    if (role?.kind === "coordinator") byTask.set(`c:${s.id}`, group);
    else if (key) byTask.set(key, group);
  }
  return out;
}

function card(facts: Facts, { head, parts }: { head: SessionInfo; parts: SessionInfo[] }): Card {
  const all = [head, ...parts.filter((p) => p.id !== head.id)];
  const role = facts.roles.get(head.id);
  const ids = new Set(all.map((s) => s.id));
  const approvals = facts.approvals.filter((a) => ids.has(a.session));
  const questions = role?.kind === "coordinator" ? facts.questions(role.task) : [];
  const plan = all.find((s) => s.planning && s.status.state === "idle");
  const failed = all.find((s) => failure(facts, s) !== null);
  const reviews = all.flatMap((s) => facts.reviews.get(s.id) ?? []);
  const waiting = all.filter((s) => facts.waitsForReview(s.id));

  const own: Needs | null =
    approvals.length > 0
      ? "approval"
      : questions.length > 0 || plan
        ? "question"
        : failed
          ? "failed"
          : waiting.length > 0
            ? "review"
            : null;
  // The one list's verdict wins where it is given, so the card and the count agree.
  const needs = facts.waits ? facts.waits(head.id) : own;
  let line = "";
  let since: number | null = null;
  if (needs === "approval") {
    const first = approvals[0];
    line = first ? (first.title ?? describeTool(first.tool, first.input, first.call).action) : "Wants approval";
    since = earliest(approvals.map((a) => a.asked_ms));
  } else if (needs === "question") {
    const first = questions[0];
    line = first?.body.kind === "question" ? first.body.text : "Its plan is ready for you to approve";
    since = first ? (first.at_ms ?? null) : (plan?.status_since_ms ?? null);
  } else if (needs === "failed") {
    const why = failed ?? head;
    line = failure(facts, why) ?? facts.label(head.id);
    const check = facts.reviews.get(why.id)?.check;
    since = check?.state === "failed" ? (facts.reviews.get(why.id)?.ready_ms ?? null) : (why.status_since_ms ?? null);
  } else if (needs === "review") {
    const items = waiting.flatMap((s) => facts.reviews.get(s.id) ?? []);
    line = items.length === 1 ? itemSummary(items[0] as ReviewItem) : `${items.length} parts to review`;
    since = earliest(items.map((i) => i.ready_ms));
  }

  const status = liveStatus(all);
  const shown = word(status, reviewState(reviews), needs);
  const column: Column = needs ? "needs" : shown === "working" || shown === "queued" ? "working" : "finished";
  if (column === "working") {
    // The core's activity, said as the live line says it; nothing reported yet is the busy line.
    const now =
      head.activity && head.status.state === "working" ? nowLine(head.status, head.activity, [], false) : null;
    line = now ?? busyLine(facts.label(head.id));
    since = head.started_ms ?? head.status_since_ms ?? null;
  } else if (column === "finished") {
    line = finishedLine(facts, head, reviews);
  }
  return {
    id: head.id,
    title: title(head),
    word: shown,
    needs,
    line,
    since,
    parts: parts.map((p) => part(facts, p)),
    repos: reviews.find((r) => r.task_repos)?.task_repos ?? [],
    column,
    full: head.access === "full_access",
  };
}

function part(facts: Facts, s: SessionInfo): Part {
  const role = facts.roles.get(s.id);
  const name =
    role?.kind === "worker" && role.attempt
      ? `Attempt ${role.attempt.number}`
      : role?.kind === "worker"
        ? role.name
        : s.title;
  const asks = facts.approvals.some((a) => a.session === s.id);
  const needs: Needs | null = asks
    ? "approval"
    : failure(facts, s) !== null
      ? "failed"
      : facts.waitsForReview(s.id)
        ? "review"
        : null;
  return { id: s.id, name, word: word(s.status, facts.reviews.get(s.id)?.state ?? null, needs) };
}

/** Why a session needs the person for a failure, or null: it failed, its setup failed or its check failed. */
function failure(facts: Facts, s: SessionInfo): string | null {
  if (s.status.state === "failed") return s.status.message;
  if (facts.setupFailed(s.id)) return facts.label(s.id);
  const item = facts.reviews.get(s.id);
  if (item?.state === "open" && item.check?.state === "failed")
    return `Check failed: ${item.check.detail ?? item.check.command}`;
  return null;
}

/** A task's state across its sessions: working while any of them works, queued while any waits for a place. */
function liveStatus(all: SessionInfo[]): AgentStatus {
  const head = all[0] as SessionInfo;
  const busy = all.find((s) => ["preparing", "starting", "working", "waiting_for_approval"].includes(s.status.state));
  if (busy) return { state: "working" };
  if (all.some((s) => s.status.state === "queued")) return { state: "queued" };
  return head.status;
}

/** One state for a task's review items: open wins, then kept, then discarded. */
function reviewState(items: ReviewItem[]): ReviewState | null {
  const states = new Set(items.map((i) => i.state));
  for (const state of ["open", "published", "partly_approved", "approved", "rejected"] as const)
    if (states.has(state)) return state;
  return null;
}

function title(s: SessionInfo): string {
  if (s.schedule) return `Scheduled · ${s.schedule}`;
  return s.title || "New task";
}

/** The second line of a working card without a reported activity: the session's own words, never just "Working". */
function busyLine(label: string): string {
  return label === "Working" || label === "Needs you" ? "Thinking" : label;
}

function finishedLine(facts: Facts, head: SessionInfo, reviews: ReviewItem[]): string {
  const label = facts.label(head.id);
  if (label.startsWith("Failed") || label === "Stopped when Ovra closed") return label;
  const item = reviews[0];
  if (item && item.files.length > 0) return itemSummary(item);
  return head.status.state === "stopped" ? "Stopped before it finished" : "No changes";
}

function earliest(times: (number | undefined)[]): number | null {
  const known = times.filter((t): t is number => typeof t === "number" && t > 0);
  return known.length > 0 ? Math.min(...known) : null;
}

/** `9 min`, `1 h 5 min`: how long since `since`, at least a minute. */
export function duration(since: number, now: number): string {
  const minutes = Math.max(1, Math.floor((now - since) / 60_000));
  if (minutes < 60) return `${minutes} min`;
  const rest = minutes % 60;
  return rest === 0 ? `${Math.floor(minutes / 60)} h` : `${Math.floor(minutes / 60)} h ${rest} min`;
}

/** The state line's time: `waiting 9 min` under Needs you, `12 min` of work under Working, nothing else. */
export function sinceText(card: Card, now: number): string {
  if (card.since === null) return "";
  if (card.column === "needs") return `waiting ${duration(card.since, now)}`;
  if (card.column === "working" && card.word === "working") return duration(card.since, now);
  return "";
}

/** The second line of a card drawn outside its true column: what happened and where it goes. */
export function settledLine(card: Card, from: Column): string {
  const to = COLUMNS.find((c) => c.key === card.column)?.name ?? "";
  const what =
    card.column === "needs"
      ? "Waits for you"
      : card.column === "finished"
        ? WORD[card.word]
        : from === "needs"
          ? "Answered"
          : "Resumed";
  return `${what} · moves to ${to} when you leave`;
}

/** How long a decided task stays on the board after it ended: then it archives itself. */
export const SETTLED_FOR_MS = 24 * 60 * 60 * 1000;

/**
 * The finished tasks that are no longer needed on the board: their result was
 * kept or discarded, and they ended a day or more ago. Stopped tasks stay, as
 * they may be resumed; Earlier tasks has them all, and Undo brings one back.
 */
export function selfArchived(
  all: Card[],
  endedAt: (id: SessionId) => number | null | undefined,
  now: number,
): SessionId[] {
  return all
    .filter((card) => card.column === "finished" && (card.word === "kept" || card.word === "discarded"))
    .filter((card) => {
      const ended = endedAt(card.id);
      return typeof ended === "number" && ended > 0 && now - ended >= SETTLED_FOR_MS;
    })
    .map((card) => card.id);
}
