// The Coordinator conversation of each project (docs/specs/redesign-list.md,
// track P), kept current from `coordinator.message`: one per transport, read
// by the Coordinator page, the list's Coordinator row (a dot for new replies) and a
// task's "Your message" in More. The person's message goes out with
// `coordinator.send` (or `orchestration.start` and `from_coordinator` for a
// task that runs another way; the box in `dock.svelte.ts`); the core writes
// both the person's line and the one that answers it.

import { SvelteMap } from "svelte/reactivity";
import type { Activity, CoordinatorEntry, CoreEvent, Decides, ProjectId, SessionId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import type { Workspace } from "../shell/workspace.svelte";

/** The answer to `reply_to` so far: its words and the tool call it runs now (`coordinator.partial`). */
export type Streamed = { reply_to: number; text: string; doing: Activity | null };

type Log = { entries: CoordinatorEntry[]; unread: number; answering: number[]; decides: Decides; readAt?: number };

/**
 * The row's quiet line, `fresh` (drawn in the accent) while a task waits for Start, and the
 * replies the person has not read: a dot on the row's mark, its words in the tooltip only
 * (owner, 2026-12-08: the dot is enough).
 */
export type RowStatus = { text: string; fresh: boolean; replies: number };

/**
 * The row's line: a task that waits for Start, then that it is answering now (it may read and run for
 * minutes, owner 2026-12-09), then a kept draft, else none; unread replies apart.
 */
export function rowStatus(unread: number, draft: string, proposed = 0, working = false): RowStatus {
  if (proposed > 0) return { text: "Waits to start", fresh: true, replies: unread };
  if (working) return { text: "Working", fresh: false, replies: unread };
  return { text: draft.trim() ? "Draft kept" : "", fresh: false, replies: unread };
}

/** Whether the person has news in `entry`, as the core counts unread lines (`Said::is_news`). */
function isNews(entry: CoordinatorEntry): boolean {
  if (entry.kind === "report") return !entry.items.every((i) => i.by_you);
  return !["you", "reacted", "edited", "fresh", "remembered", "lesson", "planned"].includes(entry.kind);
}

/** The first of the `unread` lines the person has not read, for the conversation's "New" line; null for none. */
export function firstUnread(entries: readonly CoordinatorEntry[], unread: number): number | null {
  if (unread <= 0) return null;
  const news = entries.filter(isNews);
  return news[Math.max(0, news.length - unread)]?.id ?? null;
}

/** Tasks proposed and waiting for the person's Start or Not now (Checks with you), with the person's words. */
export function openProposals(entries: readonly CoordinatorEntry[]): { reply_to: number; text: string }[] {
  return entries.flatMap((e) => {
    if (e.kind !== "proposed") return [];
    const settled = entries.some(
      (o) => (o.kind === "started" || o.kind === "not_started") && o.reply_to === e.reply_to,
    );
    const asked = entries.find((o) => o.id === e.reply_to);
    return settled ? [] : [{ reply_to: e.reply_to, text: asked?.kind === "you" ? asked.text : "" }];
  });
}

/** The person's line that started the task led by `session`, for "Your message"; null without one. */
export function startedBy(entries: readonly CoordinatorEntry[], session: SessionId): CoordinatorEntry | null {
  const started = entries.find((e) => e.kind === "started" && e.session === session);
  if (started?.kind !== "started") return null;
  return entries.find((e) => e.id === started.reply_to) ?? null;
}

/** The stopped tasks the Coordinator started again as new ones: their old rows leave the list for Earlier tasks. */
export function startedAgain(entries: readonly CoordinatorEntry[]): SessionId[] {
  return entries.flatMap((e) => (e.kind === "started" && e.again ? [e.again] : []));
}

/** Where the conversation goes on now: the lines after the last start over, and the line that started it (null for none). */
export function sinceFresh(entries: readonly CoordinatorEntry[]): {
  fresh: CoordinatorEntry | null;
  now: CoordinatorEntry[];
} {
  let at = entries.length - 1;
  while (at >= 0 && entries[at]?.kind !== "fresh") at--;
  return { fresh: entries[at] ?? null, now: entries.slice(at + 1) };
}

/** The person's own lines, oldest first, as they read now. */
export function yourLines(entries: readonly CoordinatorEntry[]): string[] {
  return entries.flatMap((e) => (e.kind === "you" ? [e.text] : []));
}

/** `entries` with `entry`, oldest first: a reload and its event can both bring it, and a line comes again when its reactions change. */
function added(entries: readonly CoordinatorEntry[], entry: CoordinatorEntry): CoordinatorEntry[] {
  if (entries.some((e) => e.id === entry.id)) return entries.map((e) => (e.id === entry.id ? entry : e));
  return [...entries, entry].sort((a, b) => a.id - b.id);
}

const DRAFTS = "ovra.coordinator.drafts";

/** The `not_started` line "Not now" leaves (the core's `NOT_NOW`): its Start still starts the task. */
export const NOT_NOW = "Not started: you said not now.";

/**
 * A project's text in the Coordinator box, kept in the browser's storage so a reload keeps it ("Draft kept"); with
 * another `key`, any other box's drafts by id (a task's reply box).
 */
export class Drafts extends SvelteMap<string, string> {
  readonly #store: Storage | null;
  readonly #key: string;

  constructor(store: Storage | null = storage(), key = DRAFTS) {
    super();
    this.#store = store;
    this.#key = key;
    try {
      const kept: unknown = JSON.parse(store?.getItem(key) ?? "{}");
      if (kept && typeof kept === "object")
        for (const [id, text] of Object.entries(kept)) if (typeof text === "string" && text) super.set(id, text);
    } catch {
      // Unreadable: start empty.
    }
  }

  override set(project: ProjectId, text: string): this {
    if (text === (this.get(project) ?? "")) return this;
    if (text) super.set(project, text);
    else super.delete(project);
    this.#save();
    return this;
  }

  override delete(id: string): boolean {
    const had = super.delete(id);
    if (had) this.#save();
    return had;
  }

  #save(): void {
    try {
      this.#store?.setItem(this.#key, JSON.stringify(Object.fromEntries(this)));
    } catch {
      // A full or blocked storage only costs the draft after a reload.
    }
  }
}

function storage(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

export class CoordinatorThreads {
  readonly #logs = new SvelteMap<ProjectId, Log>();
  readonly #watched = new Set<ProjectId>();
  /** The answer each project's Coordinator is writing now (`coordinator.partial`). */
  readonly #partials = new SvelteMap<ProjectId, Streamed>();
  /**
   * The newest streamed text not shown yet, by project. The core sends the
   * whole answer so far at each delta, dozens a second; the page draws it at
   * most every `PARTIAL_MS`, as each draw lays the page out again.
   */
  readonly #later = new Map<ProjectId, Streamed>();
  #timer: ReturnType<typeof setTimeout> | null = null;
  /** The line the page should bring into view and focus next, until it has. */
  shown = $state<number | null>(null);
  /** Whether the Coordinator page is on screen: lines that arrive then are read at once. */
  onScreen = $state<ProjectId | null>(null);
  /**
   * Whether the person looks at the window: a line that comes while it is behind another app or
   * hidden stays unread, so the page draws "New" above it when they come back.
   */
  looking = $state(true);
  /** What the box holds for each project, so the row can say "Draft kept". */
  readonly drafts = new Drafts();

  constructor(private readonly transport: Transport) {
    transport.onEvent((event) => this.apply(event));
    if (typeof window !== "undefined") {
      window.addEventListener("blur", () => (this.looking = false));
      window.addEventListener("focus", () => (this.looking = document.visibilityState !== "hidden"));
      document.addEventListener("visibilitychange", () => (this.looking = document.visibilityState !== "hidden"));
    }
    let wasOpen = false;
    transport.onStatus?.((status) => {
      if (status !== "open") return;
      // After a reconnect events may have been missed: load again.
      if (wasOpen) for (const project of this.#watched) void this.load(project);
      wasOpen = true;
    });
  }

  /** Loads `project`'s conversation once and keeps it up to date from then on. */
  watch(project: ProjectId): void {
    if (this.#watched.has(project)) return;
    this.#watched.add(project);
    void this.load(project);
  }

  /** Whether `project`'s conversation has loaded (an empty one too). */
  loaded(project: ProjectId): boolean {
    return this.#logs.has(project);
  }

  entries(project: ProjectId): CoordinatorEntry[] {
    return this.#logs.get(project)?.entries ?? [];
  }

  unread(project: ProjectId): number {
    return this.#logs.get(project)?.unread ?? 0;
  }

  /** The answer being written now, with the line it answers; null when none streams. */
  partial(project: ProjectId): Streamed | null {
    const partial = this.#partials.get(project);
    return partial && this.answering(project).includes(partial.reply_to) ? partial : null;
  }

  /** The person's lines the Coordinator is answering now ("Thinking"). */
  answering(project: ProjectId): number[] {
    return this.#logs.get(project)?.answering ?? [];
  }

  status(project: ProjectId): RowStatus {
    return rowStatus(
      this.unread(project),
      this.drafts.get(project) ?? "",
      openProposals(this.entries(project)).length,
      this.answering(project).length > 0,
    );
  }

  /** The person saw every line: the row goes quiet here at once, and in other windows by the event. */
  async read(project: ProjectId): Promise<void> {
    const log = this.#logs.get(project);
    if (!log || log.unread === 0) return;
    this.#logs.set(project, { ...log, unread: 0 });
    await this.transport.call({ method: "coordinator.read", params: { project } }).catch(() => {
      // Read again next time the page shows it.
    });
  }

  /** When the person last read `project`'s conversation, as loaded; null before the first time or before it loads. */
  readAt(project: ProjectId): number | null {
    return this.#logs.get(project)?.readAt ?? null;
  }

  /** How much `project`'s Coordinator decides alone. */
  decides(project: ProjectId): Decides {
    return this.#logs.get(project)?.decides ?? "balanced";
  }

  /** Sets how much `project`'s Coordinator decides alone: shown at once, put back if the core refuses. */
  async setDecides(project: ProjectId, decides: Decides): Promise<void> {
    const log = this.#logs.get(project);
    const before = log?.decides ?? "balanced";
    if (log) this.#logs.set(project, { ...log, decides });
    try {
      await this.transport.call({ method: "coordinator.set_decides", params: { project, decides } });
    } catch (err) {
      const now = this.#logs.get(project);
      if (now) this.#logs.set(project, { ...now, decides: before });
      throw err;
    }
  }

  /** Starts the task the Coordinator proposed for the person's line `reply_to`. */
  async start(project: ProjectId, reply_to: number): Promise<void> {
    await this.transport.call({ method: "coordinator.start", params: { project, reply_to } });
  }

  /** The person reacts to the Coordinator's line `id`, or takes it back. */
  async react(project: ProjectId, id: number, emoji: string, on: boolean): Promise<void> {
    await this.transport.call({
      method: "coordinator.react",
      params: { project, id, emoji, on },
    });
  }

  /** The person changes the words of their own line `id`; the Coordinator hears of it (docs/specs/edit-message.md). */
  async edit(project: ProjectId, id: number, text: string): Promise<void> {
    await this.transport.call({ method: "coordinator.edit", params: { project, id, text } });
  }

  /** "Not now" on the task proposed for the person's line `reply_to`: it waits no more; Start on its line still starts it. */
  async notNow(project: ProjectId, reply_to: number): Promise<void> {
    await this.transport.call({ method: "coordinator.not_now", params: { project, reply_to } });
  }

  /** Starts `project`'s conversation over; the earlier lines stay, folded away. */
  async startOver(project: ProjectId): Promise<void> {
    await this.transport.call({ method: "coordinator.start_over", params: { project } });
  }

  /** Takes back the start over at line `id`: the earlier lines show and count again. */
  async undoStartOver(project: ProjectId, id: number): Promise<void> {
    const log = this.#logs.get(project);
    if (log) this.#logs.set(project, { ...log, entries: log.entries.filter((e) => e.id !== id) });
    await this.transport.call({ method: "coordinator.undo_start_over", params: { project, id } });
  }

  /** Shows the Coordinator page at line `id` (a task's "Your message"). */
  show(workspace: Workspace, id: number): void {
    this.shown = id;
    workspace.openCoordinator();
  }

  private async load(project: ProjectId): Promise<void> {
    try {
      const { data } = await this.transport.call({ method: "coordinator.history", params: { project } });
      // Events may come while it loads: keep any line the history lacks.
      const extra = this.entries(project).filter((e) => !data.entries.some((d) => d.id === e.id));
      this.#logs.set(project, {
        entries: extra.reduce(added, data.entries),
        unread: data.unread,
        answering: data.answering ?? [],
        decides: data.decides ?? "balanced",
        ...(data.read_at_ms ? { readAt: data.read_at_ms } : {}),
      });
    } catch {
      // A core without the conversation: the page shows only its greeting.
      this.#watched.delete(project);
    }
  }

  #drawLater(): void {
    this.#timer = null;
    for (const [project, partial] of this.#later) {
      // An answer that came meanwhile ended it, or a newer line streams now.
      if (this.#partials.get(project)?.reply_to === partial.reply_to) this.#partials.set(project, partial);
    }
    this.#later.clear();
  }

  private apply(event: CoreEvent): void {
    if (event.type === "info.resync") {
      for (const project of this.#watched) void this.load(project);
      return;
    }
    if (event.type === "coordinator.partial") {
      const { project, reply_to, at = 0, doing } = event.data;
      if (!this.#watched.has(project)) return;
      const was = this.#partials.get(project);
      // The core sends only the words added since its last event.
      const last = this.#later.get(project) ?? was;
      const before = at === 0 ? "" : last?.reply_to === reply_to ? last.text : null;
      // Not what this window has (it came in midway): the answer shows when its line comes.
      if (before === null || before.length !== at) return;
      const partial = { reply_to, text: before + event.data.text, doing: doing ?? null };
      // The first words show at once, and so does each new step; more words, at the next draw.
      if (was?.reply_to !== reply_to || JSON.stringify(was.doing) !== JSON.stringify(partial.doing))
        this.#partials.set(project, partial);
      else {
        this.#later.set(project, partial);
        this.#timer ??= setTimeout(() => this.#drawLater(), PARTIAL_MS);
      }
      return;
    }
    if (event.type !== "coordinator.message") return;
    const { project, entry, removed, unread, answering = [] } = event.data;
    if (!this.#watched.has(project)) return;
    const log = this.#logs.get(project) ?? { entries: [], unread: 0, answering: [], decides: "balanced" as const };
    let entries = entry ? added(log.entries, entry) : log.entries;
    if (removed !== undefined) entries = entries.filter((e) => e.id !== removed);
    this.#logs.set(project, { ...log, entries, unread, answering });
    // The line that answers ends what streamed for it.
    const answered = entry && "reply_to" in entry ? entry.reply_to : undefined;
    if (answered !== undefined && this.#partials.get(project)?.reply_to === answered) this.#partials.delete(project);
    if (answered !== undefined && this.#later.get(project)?.reply_to === answered) this.#later.delete(project);
    if (entry && unread > 0 && this.onScreen === project && this.looking) void this.read(project);
  }
}

/** How often a streamed answer is drawn again, at most. */
const PARTIAL_MS = 100;

const instances = new WeakMap<Transport, CoordinatorThreads>();

export function coordinatorThread(transport: Transport): CoordinatorThreads {
  let threads = instances.get(transport);
  if (!threads) {
    threads = new CoordinatorThreads(transport);
    instances.set(transport, threads);
  }
  return threads;
}
