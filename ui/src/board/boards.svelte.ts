// Each task's board (`board.*`): what its workers, coordinator, Ovra and the
// person wrote there. One instance per transport, shared by the task list
// (its "Answer" chip) and the task's Board tab.

import { SvelteMap, SvelteSet } from "svelte/reactivity";
import type { BoardEntry, CoreEvent, EntryId, TaskId } from "../lib/protocol";
import type { Transport } from "../lib/transport";

/** The answer a question's Skip gives: the asker goes on without one (owner, 2026-12-08). */
export const SKIPPED = "Skipped";

/** How long a Skip waits before it goes, with Undo beside it (round 13, 5A: act at once, then Undo). */
export const SKIP_UNDO_MS = 10_000;

/** A question the person skipped, still to be sent. */
export type Skipping = { task: TaskId; question: EntryId; text: string };

export class TaskBoards {
  /** Each watched task's entries, oldest first. */
  readonly entries = new SvelteMap<TaskId, BoardEntry[]>();
  /**
   * Each watched task's questions for the person that wait, as the core counts them
   * (docs/specs/flow-state.md, D): answered, skipped, withdrawn and twin settings requests are not
   * in it. The window works none of that out itself.
   */
  private readonly open = new SvelteMap<TaskId, EntryId[]>();
  private readonly watched = new Set<TaskId>();
  /** How many changes each board's events brought: a list read while one came is older than it. */
  private readonly changes = new Map<TaskId, number>();
  /** Boards that came once, or failed to (`listed`). */
  private readonly came = new SvelteSet<TaskId>();
  /** Questions skipped a moment ago: gone from every card list, sent once their Undo time is over. */
  readonly skipping = new SvelteMap<EntryId, Skipping>();
  private readonly skipTimers = new Map<EntryId, ReturnType<typeof setTimeout>>();

  constructor(private readonly transport: Transport) {
    transport.onEvent((event) => this.apply(event));
    let wasOpen = false;
    transport.onStatus?.((status) => {
      if (status !== "open") return;
      // After a reconnect events may have been missed: load again.
      if (wasOpen) this.reload();
      wasOpen = true;
    });
  }

  /** Loads `task`'s board once and keeps it up to date from then on. */
  watch(task: TaskId): void {
    if (this.watched.has(task)) return;
    this.watched.add(task);
    void this.load(task);
  }

  /** Whether `task`'s board came once (or has none): what it asks the person is known. */
  listed(task: TaskId): boolean {
    return this.came.has(task);
  }

  /** Questions for the person on `task`'s board that wait, oldest first, as the core lists them. */
  openForPerson(task: TaskId): BoardEntry[] {
    const open = new Set(this.open.get(task) ?? []);
    return (this.entries.get(task) ?? []).filter((e) => open.has(e.id) && !this.skipping.has(e.id));
  }

  /**
   * Skips `question` of `task`: it leaves the cards at once, and the asker hears it was skipped once
   * `SKIP_UNDO_MS` is over, unless `undoSkip` takes it back first.
   */
  skip(task: TaskId, question: EntryId): void {
    const entry = (this.entries.get(task) ?? []).find((e) => e.id === question);
    const text = entry?.body.kind === "question" ? entry.body.text : "";
    this.skipping.set(question, { task, question, text });
    clearTimeout(this.skipTimers.get(question));
    this.skipTimers.set(
      question,
      setTimeout(() => {
        this.skipTimers.delete(question);
        // Off the list before it leaves `skipping`, so the card never comes back while the answer goes.
        this.open.set(
          task,
          (this.open.get(task) ?? []).filter((id) => id !== question),
        );
        this.skipping.delete(question);
        void this.answer(task, question, SKIPPED).catch(() => {});
      }, SKIP_UNDO_MS),
    );
  }

  /** Brings a skipped question back, before it went. */
  undoSkip(question: EntryId): void {
    clearTimeout(this.skipTimers.get(question));
    this.skipTimers.delete(question);
    this.skipping.delete(question);
  }

  /** The questions skipped a moment ago, of `task` or of every task. */
  skipped(task?: TaskId): Skipping[] {
    return [...this.skipping.values()].filter((s) => task === undefined || s.task === task);
  }

  async answer(task: TaskId, question: EntryId, text: string): Promise<void> {
    const { data } = await this.transport.call({ method: "board.answer", params: { task, question, text } });
    // The person's answer settles it at once; the core's event brings the rest (twins it answered too).
    this.open.set(
      task,
      (this.open.get(task) ?? []).filter((id) => id !== question),
    );
    this.add(task, data);
  }

  private async load(task: TaskId): Promise<void> {
    try {
      const before = this.changes.get(task) ?? 0;
      const { data } = await this.transport.call({ method: "board.list", params: { task } });
      // Events may come while it loads: keep any entry the list lacks.
      const listed = new Set(data.entries.map((e) => e.id));
      const extra = (this.entries.get(task) ?? []).filter((e) => !listed.has(e.id));
      this.entries.set(
        task,
        [...data.entries, ...extra].sort((a, b) => order(a.id) - order(b.id)),
      );
      // An event that came meanwhile is newer than the list, also when its entry is in the list (an answer that
      // closed a question).
      if (extra.length === 0 && (this.changes.get(task) ?? 0) === before) this.open.set(task, data.open_for_person);
    } catch {
      // A core without boards, or a task that is gone: no board to show.
      this.watched.delete(task);
    } finally {
      this.came.add(task);
    }
  }

  private reload(): void {
    for (const task of this.watched) void this.load(task);
  }

  private apply(event: CoreEvent): void {
    if (event.type === "info.resync") this.reload();
    else if (event.type === "board.changed" && this.watched.has(event.data.task)) {
      this.changes.set(event.data.task, (this.changes.get(event.data.task) ?? 0) + 1);
      this.add(event.data.task, event.data.entry);
      this.open.set(event.data.task, event.data.open_for_person);
    }
  }

  /**
   * Adds `entry` unless it is there already (the reply to the person's own
   * write and its event both bring it), also while the board still loads.
   */
  private add(task: TaskId, entry: BoardEntry): void {
    const entries = this.entries.get(task) ?? [];
    if (!entries.some((e) => e.id === entry.id))
      this.entries.set(
        task,
        [...entries, entry].sort((a, b) => order(a.id) - order(b.id)),
      );
  }
}

/** An entry's place on its board: `b12` is the twelfth. */
function order(id: EntryId): number {
  return Number(id.slice(1)) || 0;
}

const instances = new WeakMap<Transport, TaskBoards>();

export function taskBoards(transport: Transport): TaskBoards {
  let boards = instances.get(transport);
  if (!boards) {
    boards = new TaskBoards(transport);
    instances.set(transport, boards);
  }
  return boards;
}
