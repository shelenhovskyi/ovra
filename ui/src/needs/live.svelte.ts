// The one list (`queue.ts`) over the window's stores, kept current: one per
// transport, read by the top bar's count, the list, Next and the window
// title alike, so they never disagree.

import { signedOutError } from "../agents/errors";
import { type AgentSessions, agentSessions } from "../agents/sessions.svelte";
import { type ApprovalQueue, approvalQueue } from "../approvals/queue.svelte";
import { type TaskBoards, taskBoards } from "../board/boards.svelte";
import { type SessionBrowsers, sessionBrowsers } from "../browser/browser.svelte";
import { unowned } from "../kit/unowned.svelte";
import type { BoardEntry, SessionId, TaskId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { type Need, type NeedsSource, needs } from "./queue";

export class LiveNeeds {
  readonly #sessions: AgentSessions;
  readonly #approvals: ApprovalQueue;
  readonly #browsers: SessionBrowsers;
  readonly #boards: TaskBoards;

  /** Each task's lead and parts, from the sessions' roles. */
  readonly #tasks = $derived.by(() => {
    const byTask = new Map<TaskId, NeedsSource["tasks"][number]>();
    const of = (id: TaskId) => {
      let task = byTask.get(id);
      if (!task) {
        task = { id, coordinator: null, workers: [] };
        byTask.set(id, task);
      }
      return task;
    };
    for (const [session, role] of this.#sessions.roles) {
      if (role.kind === "coordinator") of(role.task).coordinator = session;
      else of(role.task).workers.push({ session, setup: role.setup, name: role.name });
    }
    return [...byTask.values()];
  });

  /** Everything that waits for the person, in walk order. */
  readonly list: Need[] = $derived.by(() => {
    const known = [...this.#sessions.byId.values()];
    const signedOut = new Map<SessionId, string>();
    for (const s of known) {
      const why = signedOutError(s.status, this.#sessions.transcripts.get(s.id));
      if (why !== null) signedOut.set(s.id, why);
    }
    const questions = new Map<TaskId, BoardEntry[]>();
    // A solo task's one agent asks the person itself (ADR 0027): its board counts too.
    for (const task of this.#tasks) questions.set(task.id, this.#boards.openForPerson(task.id));
    return needs({
      sessions: known,
      hidden: this.#sessions.closed,
      tasks: this.#tasks,
      reviews: [...this.#sessions.reviews.values()],
      approvals: this.#approvals.pending,
      arrived: this.#approvals.arrived,
      sites: this.#browsers.asks,
      questions,
      signedOut,
    });
  });

  constructor(transport: Transport) {
    this.#sessions = agentSessions(transport);
    this.#approvals = approvalQueue(transport);
    this.#browsers = sessionBrowsers(transport);
    this.#boards = taskBoards(transport);
    // A task's questions come from its board: follow each task's.
    $effect.root(() => {
      $effect(() => {
        for (const task of this.#tasks) this.#boards.watch(task.id);
      });
    });
  }
}

const instances = new WeakMap<Transport, LiveNeeds>();

export function liveNeeds(transport: Transport): LiveNeeds {
  let live = instances.get(transport);
  if (!live) {
    live = unowned(() => new LiveNeeds(transport));
    instances.set(transport, live);
  }
  return live;
}
