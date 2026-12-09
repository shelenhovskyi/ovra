// The phone's task list: one row per task, in the board's three columns
// (docs/specs/redesign-board.md, G6): Needs you, Working, Finished. A task is
// an orchestration task (its coordinator and workers, or one agent in its
// own copy) or one agent of its own. Each row has one of the board's nine
// words and one short line under its title; what needs the person, and how
// much, comes from the same list the desktop counts (`needs/queue.ts`).

import { describeTool, verbAndObject } from "../approvals/describe";
import { stepsDone } from "../home/cards";
import { type Needs, type StatusKind, statusKind, type Word, word, wordStatus } from "../kit/status";
import type {
  AgentCapacity,
  AgentStatus,
  BoardEntry,
  PermissionRequest,
  Project,
  ReviewItem,
  SessionId,
  SessionInfo,
  Shown,
  Task,
  TaskId,
} from "../lib/protocol";
import { DONE_WORDS } from "../list/groups";
import { type Need, needs, needsOf } from "../needs/queue";

/** What the list reads; `Phone` is one. */
export type TaskSource = {
  readonly sessions: SessionInfo[];
  readonly tasks: Task[];
  readonly reviews: ReviewItem[];
  readonly projects: Project[];
  readonly approvals: { readonly pending: PermissionRequest[] };
  /** Each task's open questions for the person. */
  readonly questions?: ReadonlyMap<TaskId, readonly BoardEntry[]>;
  /** What the computer's window shows; null or absent before it said (then every project shows). */
  readonly shown?: Shown | null;
};

export type PhoneTask = {
  /** The session the task's screen opens on: its coordinator, or its one agent. */
  lead: SessionId;
  /** The project it works in. */
  project: string | undefined;
  task: Task | null;
  /** The lead first, then its workers. */
  sessions: SessionId[];
  title: string;
  kind: StatusKind;
  /** Its word on the board. */
  word: Word;
  /** What of it waits for the person first; null when nothing does. */
  needs: Needs | null;
  /** One short line under the title. */
  note: string;
  /** The part of `note` that is a command or a path, shown in mono; else empty. */
  code: string;
  /** Requests waiting for the person, the oldest first. */
  asking: PermissionRequest[];
  /** Changes that wait for review on the computer. */
  reviews: ReviewItem[];
  /** Questions its agents asked the person on the task's board, oldest first. */
  questions: readonly BoardEntry[];
  /** "2/4": the steps of its lead's plan done, as the desktop's row says it; empty without a plan. */
  steps: string;
};

export type TaskGroups = Record<"needs" | "working" | "finished", PhoneTask[]>;

/** The worst first: what needs the person decides a task's status. */
const ORDER: StatusKind[] = ["needs-you", "working", "ready", "failed", "done"];

/**
 * A session a panel started to read its answer (Reviews' "Explain these
 * changes", the Git panel's summaries): research without the web, which
 * nothing else starts. The desktop leaves them out of its list too.
 */
function isHelper(session: SessionInfo): boolean {
  return session.mode === "research" && session.no_web === true;
}

/** Everything that waits for the person in the tasks the phone lists: its length is the count the desktop shows. */
export function phoneNeeds(source: TaskSource): Need[] {
  const all = everyNeed(source);
  if (!source.shown) return all;
  const listed = new Set(phoneTasks(source).map((t) => t.lead));
  return all.filter((n) => listed.has(n.lead));
}

function everyNeed(source: TaskSource): Need[] {
  return needs({
    sessions: source.sessions,
    tasks: source.tasks,
    reviews: source.reviews,
    approvals: source.approvals.pending,
    questions: source.questions,
  });
}

/**
 * The tasks the phone lists: the ones the computer's window shows. A task
 * the window archived, or of a project it closed, is left out, unless its
 * agent waits for a permission (the window asks for those from every
 * project, and an archived task that needs the person comes back there).
 */
export function phoneTasks(source: TaskSource): PhoneTask[] {
  const shown = source.shown;
  const all = everyTask(source);
  if (!shown) return all;
  const projects = new Set(shown.projects);
  const hidden = new Set(shown.hidden);
  return all.filter((t) => t.asking.length > 0 || (!hidden.has(t.lead) && !!t.project && projects.has(t.project)));
}

/** The projects to list, in the window's order; the others after, as the computer lists them. */
export function phoneProjects(source: TaskSource): Project[] {
  const order = source.shown?.projects ?? [];
  const at = (p: Project) => {
    const i = order.indexOf(p.id);
    return i < 0 ? order.length : i;
  };
  return [...source.projects].sort((a, b) => at(a) - at(b));
}

/** Whether `task` folds into its project's "N done", as on the computer (`list/groups.ts` `foldDone`). */
export function isDone(task: PhoneTask): boolean {
  return task.needs === null && DONE_WORDS.has(task.word);
}

function everyTask(source: TaskSource): PhoneTask[] {
  const waiting = everyNeed(source);
  const inTask = new Set<SessionId>();
  const out: PhoneTask[] = [];
  for (const task of source.tasks) {
    const ids = [task.coordinator, ...task.workers.map((w) => w.session)].filter((s): s is SessionId => !!s);
    for (const id of ids) inTask.add(id);
    const [lead] = ids;
    if (lead) out.push(build(source, lead, ids, task, waiting));
  }
  for (const session of source.sessions)
    if (!inTask.has(session.id) && !isHelper(session)) out.push(build(source, session.id, [session.id], null, waiting));
  return out;
}

export function groupTasks(tasks: PhoneTask[]): TaskGroups {
  const groups: TaskGroups = { needs: [], working: [], finished: [] };
  for (const task of tasks) {
    if (task.needs) groups.needs.push(task);
    else if (task.word === "working" || task.word === "queued") groups.working.push(task);
    else groups.finished.push(task);
  }
  return groups;
}

/**
 * The task a session's screen shows: the one it leads, else the session on
 * its own (a worker opened from its task's screen).
 */
export function taskOf(source: TaskSource, session: SessionId): PhoneTask | null {
  const led = everyTask(source).find((t) => t.lead === session);
  if (led) return led;
  return source.sessions.some((s) => s.id === session)
    ? build(source, session, [session], null, everyNeed(source))
    : null;
}

/** What a task's agent does, in the glossary's words (docs/glossary.md, "Words in the UI"). */
export function phrase(status: AgentStatus): string {
  switch (status.state) {
    case "queued":
      return "Waiting for a free slot";
    case "preparing":
      return "Setting up a separate copy";
    case "starting":
      return "Starting";
    case "working":
      return "Working";
    case "waiting_for_approval":
      return "Needs you";
    case "idle":
      return "Done";
    case "stopped":
      return "Stopped";
    case "failed":
      return `Failed: ${status.message}`;
  }
}

/** "+12 −3 · 2 files": what a task changed. */
export function changes(reviews: readonly ReviewItem[]): string {
  const changed = reviews.flatMap((r) => r.files);
  const added = changed.reduce((n, f) => n + f.additions, 0);
  const removed = changed.reduce((n, f) => n + f.deletions, 0);
  return `+${added} −${removed} · ${files(changed.length)}`;
}

/** "1 file" or "4 files". */
export function files(count: number): string {
  return count === 1 ? "1 file" : `${count} files`;
}

/** States in which a session is busy: its task works while one of its sessions does. */
const BUSY = ["preparing", "starting", "working", "waiting_for_approval"];

function build(source: TaskSource, lead: SessionId, ids: SessionId[], task: Task | null, waiting: Need[]): PhoneTask {
  const byId = new Map(source.sessions.map((s) => [s.id, s]));
  const sessions = ids.map((id) => byId.get(id)).filter((s): s is SessionInfo => !!s);
  const mine = new Set(ids);
  const asking = source.approvals.pending.filter((r) => mine.has(r.session));
  const reviews = source.reviews.filter((r) => r.state === "open" && mine.has(r.session));
  const waits = new Set(reviews.map((r) => r.session));
  const kinds = sessions.map((s) => ({ s, kind: statusKind(s.status, waits.has(s.id)) }));
  const questions = (task && source.questions?.get(task.id)) || [];
  const kind: StatusKind =
    asking.length || questions.length ? "needs-you" : (ORDER.find((k) => kinds.some((x) => x.kind === k)) ?? "done");
  const leadInfo = byId.get(lead);
  const [first] = asking;
  const status =
    (sessions.find((s) => BUSY.includes(s.status.state)) ?? sessions.find((s) => s.status.state === "queued"))
      ?.status ?? (leadInfo ? wordStatus(leadInfo) : undefined);
  const own = source.reviews.filter((r) => mine.has(r.session));
  const review = own.find((r) => r.state === "open" || r.state === "published") ?? own[0];
  const needs = needsOf(waiting, lead);
  const shown = status ? word(status, review?.state ?? null, needs) : "stopped";
  const over = shown === "kept" || shown === "discarded" || shown === "no-changes";
  return {
    lead,
    project: leadInfo?.project ?? task?.project,
    task,
    sessions: ids,
    title: leadInfo?.title || "Task",
    kind,
    word: shown,
    needs,
    note:
      !asking.length && questions.length
        ? `${questions.length} ${questions.length === 1 ? "question" : "questions"}`
        : note(kind, asking, reviews, kinds),
    code: kind === "needs-you" && first ? verbAndObject(describeTool(first.tool, first.input, first.call)).object : "",
    asking,
    reviews,
    questions,
    steps: task?.steps?.length ? stepsDone(task.steps, over) : "",
  };
}

function note(
  kind: StatusKind,
  asking: PermissionRequest[],
  reviews: ReviewItem[],
  kinds: { s: SessionInfo; kind: StatusKind }[],
): string {
  switch (kind) {
    case "needs-you": {
      const [first] = asking;
      return first ? describeTool(first.tool, first.input, first.call).action : "Needs you";
    }
    case "working": {
      const busy = kinds.filter((x) => x.kind === "working");
      if (kinds.length > 1) return `${busy.length} of ${kinds.length} working`;
      // The row's word already says "Working": the note adds only what differs.
      const said = busy[0] ? phrase(busy[0].s.status) : "";
      return said === "Working" ? "" : said;
    }
    case "ready":
      return changes(reviews);
    case "failed": {
      const failed = kinds.find((x) => x.kind === "failed");
      return failed ? phrase(failed.s.status) : "Failed";
    }
    case "done":
      // The word says it: Kept, Discarded or Stopped.
      return "";
  }
}

/**
 * A project's agent places on the Computer screen: "1 of 3 running", with those queued for a place. Not
 * "working": an agent that waits for the person's Allow still holds its place, and the counts above it say
 * such a task waits, not works.
 */
export function capacityLine(c: AgentCapacity): string {
  return `${c.working} of ${c.limit} running${c.queued > 0 ? `, ${c.queued} queued` : ""}`;
}
