// The phone's task list: one row per task, the way the desktop's Tasks home
// groups them. A task is an orchestration task (its coordinator and
// workers, or one agent in its own copy) or one agent of its own. Each row
// has one status of five and one short line under its title.

import { statusLabel } from "../agents/status";
import { describeTool } from "../approvals/describe";
import type { PermissionRequest, Project, ReviewItem, SessionId, SessionInfo, Task } from "../lib/protocol";
import { type StatusKind, statusKind } from "./status";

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
  /** One short line under the title. */
  note: string;
  /** Requests waiting for the person, the oldest first. */
  asking: PermissionRequest[];
  /** Changes that wait for review on the computer. */
  reviews: ReviewItem[];
};

export type TaskGroups = Record<"needs" | "working" | "ready" | "done", PhoneTask[]>;

/** The worst first: what needs the person decides a task's status. */
const ORDER: StatusKind[] = ["needs-you", "working", "ready", "failed", "done"];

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
    if (!inTask.has(session.id)) out.push(build(source, session.id, [session.id], null));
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
  return {
    lead,
    task,
    sessions: ids,
    title: leadInfo?.title || "Task",
    kind,
    note: withProject(source, note(kind, asking, reviews, kinds, leadInfo), leadInfo?.project ?? task?.project),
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
      return busy[0] ? statusLabel(busy[0].s.status) : "Working";
    }
    case "ready": {
      const changed = reviews.flatMap((r) => r.files);
      const added = changed.reduce((n, f) => n + f.additions, 0);
      const removed = changed.reduce((n, f) => n + f.deletions, 0);
      return `+${added} −${removed} · ${files(changed.length)}`;
    }
    case "failed": {
      const failed = kinds.find((x) => x.kind === "failed");
      return failed ? statusLabel(failed.s.status) : "Failed";
    }
    case "done":
      return lead ? statusLabel(lead.status) : "Done";
  }
}

/** The project's name is added only when the phone sees more than one. */
function withProject(source: TaskSource, text: string, project: string | undefined): string {
  if (source.projects.length < 2 || !project) return text;
  const name = source.projects.find((p) => p.id === project)?.name;
  return name ? `${text} · ${name}` : text;
}
