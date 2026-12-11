// The board's cards (docs/specs/redesign-board.md, 2.3): one card per task,
// read from the sessions, their review items, the pending approvals and the
// task boards' questions to the person. Pure: `columns.svelte.ts` decides
// where a card is drawn, `Card.svelte` draws it.

import { AFTER_WORDS } from "../agents/after";
import { partTitle } from "../agents/part-title";
import type { AgentSessions, SessionRole } from "../agents/sessions.svelte";
import { stillWorks } from "../agents/status";
import { nowLine } from "../agents/steps";
import { describeTool } from "../approvals/describe";
import type { ApprovalQueue } from "../approvals/queue.svelte";
import type { TaskBoards } from "../board/boards.svelte";
import { itemSummary } from "../inbox/describe";
import {
  backgroundSince,
  inBackground,
  type Needs,
  taskInBackground,
  taskStatus,
  WORD,
  type Word,
  waitingFor,
  word,
  wordStatus,
} from "../kit/status";
import { aheadText, span } from "../kit/time";
import type {
  AgentCapacity,
  BoardEntry,
  PermissionRequest,
  ProjectId,
  ReviewItem,
  ReviewState,
  Serves,
  SessionId,
  SessionInfo,
  Step,
  TaskId,
  TaskKind,
} from "../lib/protocol";
import { askLines } from "../needs/ask";
import { type Need, needsOf } from "../needs/queue";

/** The board's three columns, left to right. */
export type Column = "needs" | "working" | "finished";

const COLUMNS: { key: Column; name: string; empty: string }[] = [
  { key: "needs", name: "Needs you", empty: "Nothing waits for you." },
  { key: "working", name: "Working", empty: "No agent is working." },
  { key: "finished", name: "Finished", empty: "Finished tasks show here." },
];

/** One part of a task: a worker of its Coordinator, or one of several attempts. */
type Part = {
  id: SessionId;
  name: string;
  word: Word;
  /** Why it has not started yet, while it is queued (`AgentSessions.whyQueued`). */
  why?: string;
  /** A task an agent started for this one in another project: the project it runs in (`list/groups.ts` `underServed`). */
  elsewhere?: ProjectId;
};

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
  /** The task it follows (`docs/specs/task-after-task.md`): its row sits under that task's. */
  follows: SessionId | null;
  /** While the task it follows is not kept: what that means for this one, said instead of its word. */
  after: string | null;
  /** How far its lead's plan is, "2/4"; absent without one. */
  steps?: string;
  /** What kind of work it is, for its icon in the list; absent until the agent that names it says. */
  kind?: TaskKind;
  /** The task of another project an agent started it for (`start_task`); absent otherwise. */
  serves?: Serves;
  /** Started for a task of another project: that project's name, and the task (its lead and title), for the "from" line. */
  from?: { project: string; lead: SessionId; title: string };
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
  /** Why a queued session has not started (`AgentSessions.whyQueued`); left out, nothing is said. */
  whyQueued?: (id: SessionId) => string | null;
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
    whyQueued: (id) => sessions.whyQueued(id),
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
  // Nothing of it waits for review while any of it is still at work (as `needs/queue.ts` says).
  const waiting = all.some(stillWorks) ? [] : all.filter((s) => facts.waitsForReview(s.id));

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
    line = first?.body.kind === "question" ? askLines(first.body).title : "Its plan is ready for you to approve";
    since = first ? (first.at_ms ?? null) : (plan?.status_since_ms ?? null);
  } else if (needs === "failed") {
    const why = failed ?? head;
    line = failure(facts, why) ?? facts.label(head.id);
    const check = facts.reviews.get(why.id)?.check;
    since = check?.state === "failed" ? (facts.reviews.get(why.id)?.ready_ms ?? null) : (why.status_since_ms ?? null);
  } else if (needs === "review") {
    const items = waiting.flatMap((s) => facts.reviews.get(s.id) ?? []);
    line = items.length === 1 ? itemSummary(items[0] as ReviewItem) : `${items.length} agents to review`;
    since = earliest(items.map((i) => i.ready_ms));
  }

  const status = taskStatus(all);
  const resuming = all.find((s) => s.plan_wait_ms);
  const planWait = resuming?.plan_wait_ms ?? null;
  const setup = failed !== undefined && setupOnly(facts, failed);
  const shown = word(
    status,
    reviewState(reviews.filter((r) => counts(facts, r))),
    needs,
    setup,
    planWait !== null && (resuming?.wait_retry === true ? "retry" : true),
    taskInBackground(all),
  );
  const column: Column = needs
    ? "needs"
    : shown === "working" ||
        shown === "background" ||
        shown === "queued" ||
        shown === "waits-for-plan" ||
        shown === "tries-again"
      ? "working"
      : "finished";
  if (shown === "waits-for-plan" && planWait !== null) {
    line = "Its plan reached its usage limit. It goes on by itself when the limit resets.";
    since = planWait;
  } else if (shown === "tries-again" && planWait !== null) {
    line = "The service was busy, so its last turn stopped. It tries again by itself.";
    since = planWait;
  } else if (shown === "background" && waitingFor(all) !== null) {
    // Nobody is on a turn: the line says what the ring waits for, not a step that ended.
    line = `Waiting for ${waitingFor(all)}`;
    since = backgroundSince(head) ?? head.status_since_ms ?? null;
  } else if (column === "working") {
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
    follows: role?.kind === "worker" ? (role.after?.first ?? null) : null,
    after: afterWords(facts, head),
    ...(role?.kind === "coordinator" && role.steps?.length ? { steps: stepsDone(role.steps, settled(shown)) } : {}),
    ...(head.kind ? { kind: head.kind } : {}),
    ...(role?.kind === "worker" && role.serves ? { serves: role.serves } : {}),
  };
}

/**
 * "1/4": the steps done of all of them, so "4/4" only when the work is over; a task kept, discarded or ended
 * without changes counts every step done, though its lead never said so.
 */
export function stepsDone(steps: readonly Step[], over = false): string {
  const done = over ? steps.length : steps.filter((s) => s.state === "done").length;
  return `${done}/${steps.length}`;
}

/** Whether a task with this word is over: nothing of its plan is left to do. */
function settled(word: Word): boolean {
  return word === "kept" || word === "discarded" || word === "no-changes";
}

/**
 * What a task that follows another says in place of its word: only while that is what holds it, so a working or
 * failed task keeps its own word. It waits queued (`waits`, `discarded`), or its changes wait for the first task's
 * keep (`keep_first`).
 */
function afterWords(facts: Facts, head: SessionInfo): string | null {
  const role = facts.roles.get(head.id);
  const state = role?.kind === "worker" ? role.after?.state : null;
  if (!state) return null;
  const holds = state === "keep_first" ? facts.waitsForReview(head.id) : head.status.state === "queued";
  return holds ? AFTER_WORDS[state] : null;
}

function part(facts: Facts, s: SessionInfo): Part {
  const role = facts.roles.get(s.id);
  const name =
    role?.kind === "worker" && role.attempt
      ? `Attempt ${role.attempt.number}`
      : role?.kind === "worker"
        ? partTitle(role.name, s)
        : s.title;
  const asks = facts.approvals.some((a) => a.session === s.id);
  const needs: Needs | null = asks
    ? "approval"
    : failure(facts, s) !== null
      ? "failed"
      : facts.waitsForReview(s.id)
        ? "review"
        : null;
  const item = facts.reviews.get(s.id);
  const review = item && counts(facts, item) ? item.state : null;
  const shown = word(wordStatus(s), review, needs, setupOnly(facts, s), Boolean(s.plan_wait_ms), inBackground(s));
  const why = shown === "queued" ? facts.whyQueued?.(s.id) : null;
  return why ? { id: s.id, name, word: shown, why } : { id: s.id, name, word: shown };
}

/**
 * Whether a review item says something of its task's word: an open one only
 * while its changes wait or its check failed. A part that asked for review
 * without changing anything has nothing to review (Nothing to review), as the
 * Coordinator's report says too.
 */
function counts(facts: Facts, item: ReviewItem): boolean {
  return item.state !== "open" || facts.waitsForReview(item.session) || item.check?.state === "failed";
}

/** Whether what failed of a session is only its copy's setup: it waits for Retry or Start anyway. */
function setupOnly(facts: Facts, s: SessionInfo): boolean {
  return s.status.state !== "failed" && facts.setupFailed(s.id);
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
  return wordStatus(head).state === "stopped" ? "Stopped before it finished" : "Finished without changing files";
}

function earliest(times: (number | undefined)[]): number | null {
  const known = times.filter((t): t is number => typeof t === "number" && t > 0);
  return known.length > 0 ? Math.min(...known) : null;
}

/** `9 min`, `1 h`: how long since `since`, in the words of `kit/time.ts` (the task header says the same). */
export function duration(since: number, now: number): string {
  return span(Math.max(0, now - since));
}

/** A wait shorter than this goes unsaid (CLAUDE.md, "Minimalism first"). */
export const LONG_WAIT = 60 * 60_000;

/** The state line's time: `waiting 2 h` under Needs you once it is long, `12 min` of work under Working, nothing else. */
export function sinceText(card: Card, now: number): string {
  if (card.since === null) return "";
  if (card.word === "waits-for-plan" || card.word === "tries-again") return `until ${aheadText(card.since, now)}`;
  if (card.column === "needs") return now - card.since < LONG_WAIT ? "" : `waiting ${duration(card.since, now)}`;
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
