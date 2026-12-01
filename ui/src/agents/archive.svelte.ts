// Tasks whose work the person kept or discarded go to the archive on their
// own, once the person is not looking at them (docs/specs/task-history.md).
// Archiving stops the task, so the core removes its copies once nothing in
// them waits (`tasks::clean_up`); one that comes to need the person again
// (its keep undone, or a copy the core would not remove) comes back.

import { SvelteSet } from "svelte/reactivity";
import type { ProjectId, SessionId, SessionInfo } from "../lib/protocol";
import type { AgentSessions } from "./sessions.svelte";
import { isBusy, isEnded } from "./status";

/** Keep and Discard: the person's two final answers to a review. */
const DECIDED = new Set(["approved", "rejected"]);

export class AutoArchive {
  /** Sessions this archived, not the person: they come back when they need the person. */
  private readonly archived = new SvelteSet<SessionId>();
  /** Archives under way: closing stops the task first. */
  private readonly closing = new Set<SessionId>();
  private readonly read = new Set<ProjectId>();

  constructor(private readonly sessions: AgentSessions) {}

  /**
   * Whether the person decided all of `s`'s work: it is idle or ended, and
   * its newest review (each of a task's workers', with at least one) was
   * kept or discarded, with nothing left waiting.
   */
  decided(s: SessionInfo): boolean {
    if (!still(s)) return false;
    const role = this.sessions.roles.get(s.id);
    if (role?.kind === "coordinator") {
      const workers = this.sessions.workers(s.id);
      if ((this.sessions.failedStarts.get(s.id)?.length ?? 0) > 0) return false;
      return workers.length > 0 && workers.every((w) => this.done(w));
    }
    return this.done(s.id);
  }

  /** Whether `id`, archived by this, needs the person again. */
  needed(id: SessionId): boolean {
    const ids = [id, ...this.sessions.workers(id)];
    return ids.some((w) => {
      const role = this.sessions.roles.get(w);
      return this.sessions.waitsForReview(w) || (role?.kind === "worker" && role.kept !== null);
    });
  }

  /**
   * Archives `project`'s decided tasks but `open` (the one on screen), and
   * brings back the ones it archived that need the person again.
   */
  sweep(project: ProjectId, open: SessionId | null): void {
    this.bringBack(project);
    for (const s of this.sessions.inProject(project)) {
      if (this.sessions.closed.has(s.id)) continue;
      const role = this.sessions.roles.get(s.id);
      // A task's workers go with it.
      if (role?.kind === "worker" && role.coordinator !== null) continue;
      const onScreen = open !== null && (s.id === open || this.sessions.workers(s.id).includes(open));
      if (onScreen || this.closing.has(s.id) || !this.decided(s) || this.needed(s.id)) continue;
      void this.take(project, s.id);
    }
  }

  /** Brings back the tasks of `project` this archived that need the person again, with their parts. */
  bringBack(project: ProjectId): void {
    this.load(project);
    for (const s of this.sessions.inProject(project)) {
      if (!this.sessions.closed.has(s.id) || !this.archived.has(s.id) || !this.needed(s.id)) continue;
      this.archived.delete(s.id);
      this.save(project);
      // A task comes back with its parts, as it went.
      for (const id of [s.id, ...this.sessions.workers(s.id)]) this.sessions.reopen(id);
    }
  }

  /** Whether `id` is being archived now. */
  taking(id: SessionId): boolean {
    return this.closing.has(id);
  }

  /** Archives task `id` on the person's behalf: it comes back when it needs them again. */
  async take(project: ProjectId, id: SessionId): Promise<void> {
    this.load(project);
    if (this.closing.has(id)) return;
    this.closing.add(id);
    try {
      await this.sessions.close(id);
      if (this.sessions.closed.has(id)) {
        this.archived.add(id);
        this.save(project);
      }
    } catch {
      // It stays in the list; the person can archive it.
    } finally {
      this.closing.delete(id);
    }
  }

  private done(id: SessionId): boolean {
    const info = this.sessions.byId.get(id);
    const item = this.sessions.reviews.get(id);
    // A copy's session is known as a worker once the tasks are read: before
    // that it could be one of a task's workers, which goes only with it.
    const known = info?.mode === "direct" || this.sessions.roles.get(id)?.kind === "worker";
    return (
      info !== undefined &&
      known &&
      still(info) &&
      item !== undefined &&
      DECIDED.has(item.state) &&
      !this.sessions.waitsForReview(id)
    );
  }

  private load(project: ProjectId): void {
    if (this.read.has(project)) return;
    this.read.add(project);
    try {
      const ids: unknown = JSON.parse(localStorage.getItem(key(project)) ?? "[]");
      if (Array.isArray(ids)) for (const id of ids) if (typeof id === "string") this.archived.add(id as SessionId);
    } catch {
      // Nothing remembered: none come back after a restart.
    }
  }

  private save(project: ProjectId): void {
    const ids = this.sessions
      .inProject(project)
      .map((s) => s.id)
      .filter((id) => this.archived.has(id));
    try {
      localStorage.setItem(key(project), JSON.stringify(ids));
    } catch {
      // Storage may be full or blocked: remembered for this window only.
    }
  }
}

/** Not working, waiting to start or being set up. */
function still(s: SessionInfo): boolean {
  return !isBusy(s.status) && s.status.state !== "queued" && (s.status.state === "idle" || isEnded(s.status));
}

function key(project: ProjectId): string {
  return `ovra.agents.auto_archived.${project}`;
}

const instances = new WeakMap<AgentSessions, AutoArchive>();

export function autoArchive(sessions: AgentSessions): AutoArchive {
  let archive = instances.get(sessions);
  if (!archive) {
    archive = new AutoArchive(sessions);
    instances.set(sessions, archive);
  }
  return archive;
}
