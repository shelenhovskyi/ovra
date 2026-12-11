// What the phone shows, kept from the computer's answers and events. The
// computer decides what a phone may see and do (`crates/core/src/companion.rs`);
// this only reads it back.

import { SvelteMap } from "svelte/reactivity";
import { take } from "../agents/reactions";
import { isBusy } from "../agents/status";
import { ApprovalQueue } from "../approvals/queue.svelte";
import { changeNote } from "../coordinator/questions";
import { type CoordinatorThreads, coordinatorThread } from "../coordinator/thread.svelte";
import type {
  AccessLevel,
  AgentCapacity,
  AgentMessage,
  BoardEntry,
  CoreEvent,
  Group,
  KeepAwakeMode,
  PowerState,
  Project,
  ProjectId,
  Reaction,
  Request,
  ReviewItem,
  SessionId,
  SessionInfo,
  Shown,
  Task,
  TaskId,
} from "../lib/protocol";
import { type ConnectionStatus, CoreError, type Transport } from "../lib/transport";
import { saveReached } from "./offline";

/** A Web Push subscription as `PushSubscription.toJSON()` gives it. */
export type PushSubscriptionJson = { endpoint: string; keys: { p256dh: string; auth: string } };

/**
 * Requests only a phone sends; the phone listener answers them itself and
 * never passes them to the core (`crates/remote`).
 */
type PhoneRequest =
  | { method: "phone.forget" }
  /** Answers at once: how `socket.ts` tells a live socket from a dead one. */
  | { method: "phone.ping" }
  | { method: "phone.push_key" }
  | { method: "phone.push_subscribe"; params: { subscription: PushSubscriptionJson | null } }
  | { method: "phone.quiet"; params?: { quiet: QuietHours | null } };

type PhoneResult<R extends PhoneRequest> = R extends { method: "phone.push_key" }
  ? { key: string }
  : R extends { method: "phone.quiet"; params: object }
    ? null
    : R extends { method: "phone.quiet" }
      ? { quiet: QuietHours | null }
      : null;

/**
 * A nightly window without pushes, in minutes after the phone's own
 * midnight; `offset` is the phone's minutes east of UTC, which the computer
 * needs to know when that is.
 */
export type QuietHours = { from: number; to: number; offset: number };

/** This phone's minutes east of UTC now. */
export function utcOffset(date = new Date()): number {
  return -date.getTimezoneOffset();
}

export function errorText(err: unknown): string {
  if (err instanceof CoreError) return err.error.message;
  return err instanceof Error ? err.message : String(err);
}

export class Phone {
  status = $state<ConnectionStatus>("connecting");
  /** The last try to reach the computer failed, and none has worked since. */
  unreachable = $state(false);
  projects = $state<Project[]>([]);
  /** The person's groups of projects, each with its own Coordinator (ADR 0038). */
  groups = $state<Group[]>([]);
  sessions = $state<SessionInfo[]>([]);
  tasks = $state<Task[]>([]);
  reviews = $state<ReviewItem[]>([]);
  power = $state<PowerState | null>(null);
  /** What the computer's window shows; null until it said (then every project shows). */
  shown = $state<Shown | null>(null);
  readonly capacity = new SvelteMap<ProjectId, AgentCapacity>();
  /** Transcripts of the sessions opened on this phone. */
  readonly transcripts = new SvelteMap<SessionId, AgentMessage[]>();
  /** The number of the last message in each of `transcripts`: a message event at or below it is already there. */
  private readonly seqs = new Map<SessionId, number>();
  /** Each message's number; `transcripts` leave out `reacted` entries, so it is not its place. */
  private readonly numbers = new WeakMap<AgentMessage, number>();
  /** Each session's reactions by message number (docs/specs/reactions.md). */
  readonly reactions = new SvelteMap<SessionId, Map<number, Reaction[]>>();
  readonly approvals: ApprovalQueue;
  /** Each coordinator task's board, for its questions to the person (docs/specs/deferred-questions.md). */
  readonly boards = new SvelteMap<TaskId, BoardEntry[]>();
  /** Each task's questions for the person that wait, as the core lists them (docs/specs/flow-state.md, D). */
  private readonly waiting = new SvelteMap<TaskId, string[]>();
  /** Each project's Coordinator conversation, as the desktop keeps it; loaded once its screen opens. */
  readonly coordinator: CoordinatorThreads;
  /** This phone's quiet hours, as the computer keeps them; `undefined` until read. */
  quiet = $state<QuietHours | null | undefined>(undefined);
  error = $state<string | null>(null);
  loaded = $state(false);
  /** "Change access from the phone", turned on at the computer (ADR 0014, amendment 2026-12-07). */
  changeAccess = $state(false);

  /** `check` is the phone link's own (`socket.ts`); tests pass a plain transport. */
  constructor(readonly transport: Transport & { check?: () => void }) {
    this.approvals = new ApprovalQueue(transport);
    this.coordinator = coordinatorThread(transport);
    transport.onEvent((event) => this.apply(event));
    if (transport.onStatus) {
      transport.onStatus((status) => {
        this.status = status;
        if (status === "closed") this.unreachable = true;
        if (status === "open") {
          this.unreachable = false;
          saveReached(Date.now());
          void this.load();
        }
      });
    } else {
      this.status = "open";
      void this.load();
    }
  }

  /** Makes sure the phone is connected now, instead of waiting for the next retry. */
  retry(): void {
    this.transport.check?.();
  }

  /** Sends a request only the phone listener knows. */
  phoneCall<R extends PhoneRequest>(request: R): Promise<PhoneResult<R>> {
    // Same frames as core requests; the listener answers these itself.
    return this.transport.call(request as unknown as Request) as unknown as Promise<PhoneResult<R>>;
  }

  async load(): Promise<void> {
    try {
      const [{ data: projects }, { data: power }, shown] = await Promise.all([
        this.transport.call({ method: "projects.list" }),
        this.transport.call({ method: "power.get" }),
        // An older computer does not know it: every project shows.
        this.transport.call({ method: "projects.shown" }).then(
          (r) => r.data,
          () => null,
        ),
      ]);
      this.projects = projects;
      // An older computer has no groups: none.
      this.groups = await this.transport.call({ method: "projects.groups" }).then(
        (r) => r.data,
        () => [],
      );
      this.power = power;
      this.shown = shown;
      // One project that cannot load (its folder moved, git missing) hides
      // only itself; the error shows when none loads.
      const settled = await Promise.allSettled(projects.map((p) => this.loadProject(p.id)));
      const lists = settled.flatMap((r) => (r.status === "fulfilled" ? [r.value] : []));
      const failed = settled.find((r) => r.status === "rejected");
      if (lists.length === 0 && failed) throw failed.reason;
      this.sessions = lists.flatMap((l) => l.sessions);
      this.tasks = lists.flatMap((l) => l.tasks);
      this.reviews = lists.flatMap((l) => l.reviews);
      for (const id of this.transcripts.keys()) void this.loadTranscript(id);
      void this.loadQuiet();
      void this.transport.call({ method: "agents.access_switches" }).then(
        ({ data }) => (this.changeAccess = data?.phone_access === true),
        () => (this.changeAccess = false),
      );
      this.error = null;
      this.loaded = true;
    } catch (err) {
      this.error = `Could not load from the computer: ${errorText(err)}`;
    }
  }

  private async loadProject(project: ProjectId) {
    const [sessions, tasks, reviews, capacity] = await Promise.all([
      this.transport.call({ method: "agents.list", params: { project } }),
      this.transport.call({ method: "orchestration.list", params: { project } }),
      this.transport.call({ method: "review.list", params: { project } }),
      this.transport.call({ method: "agents.capacity", params: { project } }),
    ]);
    this.capacity.set(project, capacity.data);
    await Promise.all(
      tasks.data
        .filter((t) => t.coordinator)
        .map(async (t) => {
          const { data } = await this.transport.call({ method: "board.list", params: { task: t.id } });
          // Entries that came as events while the list was on its way stay.
          const known = new Set(data.entries.map((e) => e.id));
          const later = (this.boards.get(t.id) ?? []).filter((e) => !known.has(e.id));
          this.boards.set(t.id, [...data.entries, ...later]);
          if (later.length === 0) this.waiting.set(t.id, data.open_for_person);
        }),
    );
    return { sessions: sessions.data, tasks: tasks.data, reviews: reviews.data };
  }

  private async reloadProject(project: ProjectId): Promise<void> {
    try {
      const { sessions, tasks, reviews } = await this.loadProject(project);
      this.sessions = [...this.sessions.filter((s) => s.project !== project), ...sessions];
      this.tasks = [...this.tasks.filter((t) => t.project !== project), ...tasks];
      this.reviews = [...this.reviews.filter((r) => r.project !== project), ...reviews];
    } catch {
      // As on the first load, one project that cannot load hides nothing
      // else: what it showed stays until a reading succeeds.
    }
  }

  async loadTranscript(session: SessionId): Promise<void> {
    try {
      const { data } = await this.transport.call({ method: "agents.transcript", params: { session } });
      const list: AgentMessage[] = [];
      const reactions = new Map<number, Reaction[]>();
      const first = data.seq - data.messages.length + 1;
      data.messages.forEach((message, i) => {
        take(message, first + i, list, this.numbers, reactions);
      });
      this.seqs.set(session, data.seq);
      this.transcripts.set(session, list);
      this.reactions.set(session, reactions);
    } catch (err) {
      this.error = `Could not load the conversation: ${errorText(err)}`;
    }
  }

  /** The reactions on `message` of `session`'s transcript. */
  reactionsOf(session: SessionId, message: AgentMessage): readonly Reaction[] {
    const seq = this.numbers.get(message);
    return (seq !== undefined && this.reactions.get(session)?.get(seq)) || [];
  }

  /** The person reacts to the agent's `message`, or takes it back. */
  async react(session: SessionId, message: AgentMessage, emoji: string, on: boolean): Promise<void> {
    const seq = this.numbers.get(message);
    if (seq === undefined) return;
    try {
      await this.transport.call({
        method: "agents.react",
        params: { session, seq, emoji, on },
      });
    } catch (err) {
      this.error = `Could not react: ${errorText(err)}`;
    }
  }

  /** The person changes the words of their own `message` to `text`; the agent hears of it (docs/specs/edit-message.md). */
  async editSent(session: SessionId, message: AgentMessage, text: string): Promise<void> {
    const seq = this.numbers.get(message);
    if (seq === undefined) return;
    try {
      await this.transport.call({ method: "agents.edit_sent", params: { session, seq, text } });
    } catch (err) {
      this.error = `Could not edit: ${errorText(err)}`;
    }
  }

  /** The person changes the words of their own Coordinator line `id`. */
  async editLine(project: ProjectId, id: number, text: string): Promise<void> {
    try {
      await this.transport.call({ method: "coordinator.edit", params: { project, id, text } });
    } catch (err) {
      this.error = `Could not edit: ${errorText(err)}`;
    }
  }

  /** The person reacts to the Coordinator's line `id`, or takes it back. */
  async reactLine(project: ProjectId, id: number, emoji: string, on: boolean): Promise<void> {
    try {
      await this.transport.call({
        method: "coordinator.react",
        params: { project, id, emoji, on },
      });
    } catch (err) {
      this.error = `Could not react: ${errorText(err)}`;
    }
  }

  project(id: ProjectId): Project | undefined {
    return this.projects.find((p) => p.id === id);
  }

  session(id: SessionId): SessionInfo | undefined {
    return this.sessions.find((s) => s.id === id);
  }

  /** Sends `text` to the agent as the person's reply; `false` if it failed. */
  async reply(session: SessionId, text: string): Promise<boolean> {
    return this.run(() => this.transport.call({ method: "agents.send", params: { session, text } }));
  }

  /** Each task's questions for the person that wait, oldest first, as the core lists them. */
  get questions(): Map<TaskId, BoardEntry[]> {
    const out = new Map<TaskId, BoardEntry[]>();
    for (const [task, entries] of this.boards) {
      const waiting = new Set(this.waiting.get(task) ?? []);
      const open = entries.filter((e) => waiting.has(e.id));
      if (open.length > 0) out.set(task, open);
    }
    return out;
  }

  /** Answers a question on `task`'s board as the person; `false` if it failed. */
  answer(task: TaskId, question: string, text: string): Promise<boolean> {
    return this.run(async () => {
      const { data } = await this.transport.call({ method: "board.answer", params: { task, question, text } });
      // The answer settles it at once; the core's event brings the rest.
      this.waiting.set(
        task,
        (this.waiting.get(task) ?? []).filter((id) => id !== question),
      );
      this.add(task, data);
    });
  }

  /**
   * Changes the answer to a question Ovra or the person already answered: a note on `task`'s board
   * that the desktop and the agents read as the new answer (coordinator/questions.ts, `changeNote`).
   */
  change(task: TaskId, question: BoardEntry, option: string): Promise<boolean> {
    return this.run(async () => {
      const { data } = await this.transport.call({
        method: "board.post",
        params: { task, text: changeNote(question, option) },
      });
      this.add(task, data);
    });
  }

  private add(task: TaskId, entry: BoardEntry): void {
    const entries = this.boards.get(task) ?? [];
    if (!entries.some((e) => e.id === entry.id)) this.boards.set(task, [...entries, entry]);
  }

  /**
   * Tells `project`'s Coordinator `text`: it answers, or starts a task for
   * it (never at Bypass from a phone). With `askFirst` the task asks before
   * each step; the computer never lets a phone ask for more than the
   * project gives.
   */
  tell(project: ProjectId, text: string, askFirst = false): Promise<boolean> {
    return this.run(() =>
      this.transport.call({
        method: "coordinator.send",
        params: askFirst ? { project, text, access: "ask_first" } : { project, text },
      }),
    );
  }

  /** Starts the task the Coordinator proposed for the person's line `reply_to`. */
  startProposed(project: ProjectId, reply_to: number): Promise<boolean> {
    return this.run(() => this.coordinator.start(project, reply_to));
  }

  /** "Not now" on the task proposed for the person's line `reply_to`. */
  notNow(project: ProjectId, reply_to: number): Promise<boolean> {
    return this.run(() => this.coordinator.notNow(project, reply_to));
  }

  /** Keeps each of `items` as the person reviewed it, without a commit or protected files; `false` if one failed. */
  keep(items: readonly ReviewItem[]): Promise<boolean> {
    return this.run(async () => {
      for (const item of items) {
        await this.transport.call({
          method: "review.approve",
          params: { id: item.id, commit: null, fingerprint: item.fingerprint },
        });
      }
    });
  }

  /** Takes back the keep of each of `items`. */
  undoKeep(items: readonly ReviewItem[]): Promise<boolean> {
    return this.run(async () => {
      for (const item of items) await this.transport.call({ method: "review.undo_keep", params: { id: item.id } });
    });
  }

  /** Discards each of `items`: its copy keeps the work for its Undo (ADR 0014, amendment 2026-12-07). */
  discard(items: readonly ReviewItem[]): Promise<boolean> {
    return this.run(async () => {
      for (const item of items) await this.transport.call({ method: "review.reject", params: { id: item.id } });
    });
  }

  /** Brings back what the last discard of each of `items` dropped. */
  undoDiscard(items: readonly ReviewItem[]): Promise<boolean> {
    return this.run(async () => {
      for (const item of items) await this.transport.call({ method: "review.undo_reject", params: { id: item.id } });
    });
  }

  /** Approves the plan of a session in plan first: it may change files and goes ahead. */
  approvePlan(session: SessionId): Promise<boolean> {
    return this.run(() => this.transport.call({ method: "agents.approve_plan", params: { session } }));
  }

  /** Sets a task's level, with "Change access from the phone" on. */
  setAccess(session: SessionId, level: AccessLevel): Promise<boolean> {
    return this.run(() => this.transport.call({ method: "agents.set_access", params: { session, level } }));
  }

  /** Stops the turn that runs now; the session stays. */
  interrupt(session: SessionId): Promise<boolean> {
    return this.run(() => this.transport.call({ method: "agents.interrupt", params: { session } }));
  }

  /** Ends the session. */
  stop(session: SessionId): Promise<boolean> {
    return this.run(() => this.transport.call({ method: "agents.stop", params: { session } }));
  }

  /** Ends every session that works or waits now, in every project; how many, or null when one did not stop. */
  async stopAll(): Promise<number | null> {
    const busy = this.sessions.filter((s) => isBusy(s.status));
    const results = await Promise.allSettled(
      busy.map((s) => this.transport.call({ method: "agents.stop", params: { session: s.id } })),
    );
    const failed = results.find((r) => r.status === "rejected");
    if (!failed) return busy.length;
    this.error = errorText(failed.reason);
    return null;
  }

  /** Reads the quiet hours, and moves them with the phone when its time zone or summer time changed. */
  private async loadQuiet(): Promise<void> {
    try {
      const { quiet } = await this.phoneCall({ method: "phone.quiet" });
      this.quiet = quiet;
      if (quiet && quiet.offset !== utcOffset()) await this.setQuiet({ ...quiet, offset: utcOffset() });
    } catch {
      // An older computer without quiet hours: the switch stays hidden.
      this.quiet = undefined;
    }
  }

  /** Keeps `quiet` on the computer, or turns quiet hours off with null. */
  setQuiet(quiet: QuietHours | null): Promise<boolean> {
    return this.run(async () => {
      await this.phoneCall({ method: "phone.quiet", params: { quiet } });
      this.quiet = quiet;
    });
  }

  setMode(mode: KeepAwakeMode): Promise<boolean> {
    return this.run(async () => {
      this.power = (await this.transport.call({ method: "power.set_mode", params: { mode } })).data;
    });
  }

  private async run(work: () => Promise<unknown>): Promise<boolean> {
    try {
      await work();
      this.error = null;
      return true;
    } catch (err) {
      this.error = errorText(err);
      return false;
    }
  }

  private apply(event: CoreEvent): void {
    switch (event.type) {
      case "info.resync":
        void this.load();
        return;
      case "agents.status": {
        const { session, project, status } = event.data;
        if (this.sessions.some((s) => s.id === session)) {
          this.sessions = this.sessions.map((s) => (s.id === session ? { ...s, status } : s));
        } else void this.reloadProject(project);
        return;
      }
      case "agents.planning": {
        const { session, planning } = event.data;
        this.sessions = this.sessions.map((s) => (s.id === session ? { ...s, planning } : s));
        return;
      }
      case "agents.message": {
        const { session, message, seq } = event.data;
        const kept = this.transcripts.get(session);
        // The reply to agents.transcript can overtake this event and hold the message already.
        if (kept && seq > (this.seqs.get(session) ?? 0)) {
          this.seqs.set(session, seq);
          // A reaction or an edit changes what is there; anything else joins the end.
          const reactions = new Map(this.reactions.get(session));
          const list = [...kept];
          take(message, seq, list, this.numbers, reactions);
          this.reactions.set(session, reactions);
          this.transcripts.set(session, list);
        }
        return;
      }
      case "orchestration.changed":
      case "review.changed":
        void this.reloadProject(event.data.project);
        return;
      case "agents.limit_changed":
        for (const project of this.capacity.keys()) void this.reloadProject(project);
        return;
      case "board.changed":
        this.add(event.data.task, event.data.entry);
        this.waiting.set(event.data.task, event.data.open_for_person);
        return;
      case "projects.shown": {
        this.shown = event.data;
        // A project the window opened that this phone has not read yet.
        if (this.loaded && event.data.projects.some((id) => !this.project(id))) void this.load();
        return;
      }
      case "power.changed":
        this.power = event.data;
        return;
      default:
        return;
    }
  }
}
