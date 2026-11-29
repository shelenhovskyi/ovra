// The phone's task list: one row per task, the way the desktop's Tasks home
// groups them. A task is an orchestration task (its coordinator and
// workers, or one agent in its own copy) or one agent of its own. Each row
// has one status of five and one short line under its title.

import { describeTool, verbAndObject } from "../approvals/describe";
import { isStill, type StatusKind, statusKind } from "../kit/status";
import type {
  AgentStatus,
  PermissionRequest,
  Project,
  ReviewItem,
  SessionId,
  SessionInfo,
  Task,
} from "../lib/protocol";

/** What the list reads; `Phone` is one. */
export type TaskSource = {
  readonly sessions: SessionInfo[];
  readonly tasks: Task[];
  readonly reviews: ReviewItem[];
  readonly projects: Project[];
  readonly approvals: { readonly pending: PermissionRequest[] };
};

export type PhoneTask = {
  /** The session the task's screen opens on: its coordinator, or its one agent. */
  lead: SessionId;
  task: Task | null;
  /** The lead first, then its workers. */
  sessions: SessionId[];
  title: string;
  kind: StatusKind;
  /** Working, but nothing of it has begun: its glyph stands still. */
  still: boolean;
  /** One short line under the title. */
  note: string;
  /** The part of `note` that is a command or a path, shown in mono; else empty. */
  code: string;
  /** Requests waiting for the person, the oldest first. */
  asking: PermissionRequest[];
  /** Changes that wait for review on the computer. */
  reviews: ReviewItem[];
};

export type TaskGroups = Record<"needs" | "working" | "ready" | "done", PhoneTask[]>;

/** The worst first: what needs the person decides a task's status. */
const ORDER: StatusKind[] = ["needs-you", "working", "ready", "failed", "done"];

/**
 * A session a panel started to read its answer (Reviews' "Explain these
 * changes", the Git panel's summaries): research without web search, which
 * nothing else starts. The desktop leaves them out of its list too.
 */
function isHelper(session: SessionInfo): boolean {
  return session.mode === "research" && session.no_web === true;
}

export function phoneTasks(source: TaskSource): PhoneTask[] {
  const inTask = new Set<SessionId>();
  const out: PhoneTask[] = [];
  for (const task of source.tasks) {
    const ids = [task.coordinator, ...task.workers.map((w) => w.session)].filter((s): s is SessionId => !!s);
    for (const id of ids) inTask.add(id);
    const [lead] = ids;
    if (lead) out.push(build(source, lead, ids, task));
  }
  for (const session of source.sessions)
    if (!inTask.has(session.id) && !isHelper(session)) out.push(build(source, session.id, [session.id], null));
  return out;
}

export function groupTasks(tasks: PhoneTask[]): TaskGroups {
  const groups: TaskGroups = { needs: [], working: [], ready: [], done: [] };
  for (const task of tasks) {
    if (task.kind === "needs-you") groups.needs.push(task);
    else if (task.kind === "working") groups.working.push(task);
    else if (task.kind === "ready") groups.ready.push(task);
    else groups.done.push(task);
  }
  return groups;
}

/**
 * The task a session's screen shows: the one it leads, else the session on
 * its own (a worker opened from its task's screen).
 */
export function taskOf(source: TaskSource, session: SessionId): PhoneTask | null {
  const led = phoneTasks(source).find((t) => t.lead === session);
  if (led) return led;
  return source.sessions.some((s) => s.id === session) ? build(source, session, [session], null) : null;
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

/** "1 file" or "4 files". */
export function files(count: number): string {
  return count === 1 ? "1 file" : `${count} files`;
}

function build(source: TaskSource, lead: SessionId, ids: SessionId[], task: Task | null): PhoneTask {
  const byId = new Map(source.sessions.map((s) => [s.id, s]));
  const sessions = ids.map((id) => byId.get(id)).filter((s): s is SessionInfo => !!s);
  const mine = new Set(ids);
  const asking = source.approvals.pending.filter((r) => mine.has(r.session));
  const reviews = source.reviews.filter((r) => r.state === "open" && mine.has(r.session));
  const waits = new Set(reviews.map((r) => r.session));
  const kinds = sessions.map((s) => ({ s, kind: statusKind(s.status, waits.has(s.id)) }));
  const kind: StatusKind = asking.length ? "needs-you" : (ORDER.find((k) => kinds.some((x) => x.kind === k)) ?? "done");
  const leadInfo = byId.get(lead);
  const [first] = asking;
  return {
    lead,
    task,
    sessions: ids,
    title: leadInfo?.title || "Task",
    kind,
    still: kind === "working" && kinds.every((x) => x.kind !== "working" || isStill(x.s.status)),
    note: withProject(source, note(kind, asking, reviews, kinds, leadInfo), leadInfo?.project ?? task?.project),
    code: kind === "needs-you" && first ? verbAndObject(describeTool(first.tool, first.input, first.call)).object : "",
    asking,
    reviews,
  };
}

function note(
  kind: StatusKind,
  asking: PermissionRequest[],
  reviews: ReviewItem[],
  kinds: { s: SessionInfo; kind: StatusKind }[],
  lead: SessionInfo | undefined,
): string {
  switch (kind) {
    case "needs-you": {
      const [first] = asking;
      return first ? describeTool(first.tool, first.input, first.call).action : "Needs you";
    }
    case "working": {
      const busy = kinds.filter((x) => x.kind === "working");
      if (kinds.length > 1) return `${busy.length} of ${kinds.length} working`;
      return busy[0] ? phrase(busy[0].s.status) : "Working";
    }
    case "ready": {
      const changed = reviews.flatMap((r) => r.files);
      const added = changed.reduce((n, f) => n + f.additions, 0);
      const removed = changed.reduce((n, f) => n + f.deletions, 0);
      return `+${added} −${removed} · ${files(changed.length)}`;
    }
    case "failed": {
      const failed = kinds.find((x) => x.kind === "failed");
      return failed ? phrase(failed.s.status) : "Failed";
    }
    case "done":
      return lead ? phrase(lead.status) : "Done";
  }
}

/** The project's name is added only when the phone sees more than one. */
function withProject(source: TaskSource, text: string, project: string | undefined): string {
  if (source.projects.length < 2 || !project) return text;
  const name = source.projects.find((p) => p.id === project)?.name;
  return name ? `${text} · ${name}` : text;
}
