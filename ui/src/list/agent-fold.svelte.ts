// Which tasks' agents the person folded under their row, and which tasks show
// all their finished agents under the branch's "+N more" (owner, 2026-12-08): the
// person's choice per task, kept in the page's storage so switching projects
// or reloading shows the same. Never folded by itself: a task's agents show
// until the person folds them.

import type { SessionId } from "../lib/protocol";

const FOLDED = "ovra.list.agents_folded";
const DONE = "ovra.list.agents_done_open";
const ALIKE = "ovra.list.agents_alike_open";

function read(key: string): SessionId[] {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(key) ?? "[]");
    return Array.isArray(value) ? value.filter((id): id is SessionId => typeof id === "string") : [];
  } catch {
    return [];
  }
}

function write(key: string, ids: SessionId[]): void {
  try {
    localStorage.setItem(key, JSON.stringify(ids));
  } catch {
    // No storage: the choice lasts this page.
  }
}

const flip = (ids: SessionId[], id: SessionId) => (ids.includes(id) ? ids.filter((x) => x !== id) : [...ids, id]);

class AgentFold {
  private folded = $state<SessionId[]>(read(FOLDED));
  private done = $state<SessionId[]>(read(DONE));
  private alike = $state<SessionId[]>(read(ALIKE));

  /** Tests: every task unfolded again, as storage is cleared. */
  reset(): void {
    this.folded = [];
    this.done = [];
    this.alike = [];
  }

  isFolded(task: SessionId): boolean {
    return this.folded.includes(task);
  }

  toggle(task: SessionId): void {
    this.folded = flip(this.folded, task);
    write(FOLDED, this.folded);
  }

  doneOpen(task: SessionId): boolean {
    return this.done.includes(task);
  }

  toggleDone(task: SessionId): void {
    this.done = flip(this.done, task);
    write(DONE, this.done);
  }

  /** The task's agents in its own state show one by one, not as one "+N agents" line. */
  alikeOpen(task: SessionId): boolean {
    return this.alike.includes(task);
  }

  toggleAlike(task: SessionId): void {
    this.alike = flip(this.alike, task);
    write(ALIKE, this.alike);
  }
}

export const agentFold = new AgentFold();
