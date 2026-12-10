// Review items of the open project, kept current from `review.changed`
// events. The core is the source of truth: nothing here approves, rejects or
// merges on its own; every action is one call made for a person's press.

import { untrack } from "svelte";
import type {
  CoreEvent,
  FileChange,
  Hunk,
  LineComment,
  PrDraft,
  ProjectId,
  PrPrepared,
  PullRequest,
  RecordedFrame,
  RecordingInfo,
  Request,
  ReviewId,
  ReviewItem,
  ReviewWarning,
  SessionId,
  ShotInfo,
} from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";

/** What the last `review.update` of an item did (`docs/specs/main-moved.md`). */
export type Updated = {
  id: ReviewId;
  /** Files of the project that came in. */
  files: number;
  /** Written with conflict markers when `written`; else why nothing was written. */
  conflicts: string[];
  written: boolean;
};

/** What the last approve, reject or undo did, and what it left for the person. */
export type Outcome = {
  id: ReviewId;
  action:
    | "approved"
    | "rejected"
    | "undone"
    | "unkept"
    | "resolved"
    | "taken"
    | "untaken"
    | "discarded_part"
    | "undone_part";
  conflicts: string[];
  /** Files a reject restored, or an undo put back. */
  restored: string[];
  /** The commit message an approve committed with. */
  commit?: string | null;
};

const LIST_FAILED = "Could not list reviews: ";

export class ReviewInbox {
  /** Items of `project`, newest first, as the core lists them. */
  items = $state<ReviewItem[]>([]);
  project = $state<ProjectId | null>(null);
  loading = $state(false);
  error = $state<string | null>(null);
  /** Items with an action on the way; their buttons wait for the answer. */
  busy = $state<ReviewId[]>([]);
  outcome = $state<Outcome | null>(null);
  updated = $state<Updated | null>(null);
  /** Bumped whenever the core says an item changed, so open diffs reload. */
  changes = $state(0);
  /** An agent asked to show a review since Reviews was last open; the title bar's button says so. */
  asked = $state(false);
  /**
   * Changes shows only what each item's latest turn changed, where an earlier
   * turn came before it (`ReviewItem.last_step`); Keep and Discard still act
   * on all of them.
   */
  lastStepOnly = $state(false);
  /** The last step's files of the items that have one, while `lastStepOnly` is on. */
  private steps = $state(new Map<ReviewId, FileChange[]>());
  private latest = 0;
  private inFlight = false;
  private again = false;
  private readonly off: (() => void)[];

  constructor(private readonly transport: Transport) {
    let wasOpen = false;
    this.off = [
      transport.onEvent((event) => this.apply(event)),
      transport.onStatus?.((status) => {
        if (status !== "open") return;
        // Events may have been missed while disconnected.
        if (wasOpen) void this.reload();
        wasOpen = true;
      }) ?? (() => {}),
    ];
  }

  /** Stops following the core. */
  dispose(): void {
    for (const off of this.off) off();
  }

  get open(): ReviewItem[] {
    return this.items.filter((item) => item.state === "open");
  }

  /**
   * Open items with at least one of the agent's files or a changed git hook
   * or config file, and partly approved ones: what waits for the person.
   */
  get waiting(): ReviewItem[] {
    return this.items.filter(
      (item) =>
        item.state === "partly_approved" ||
        (item.state === "open" && (item.git_changes.length > 0 || item.files.some((f) => f.by !== "outside"))),
    );
  }

  /** Shows `project`'s items; null clears the list. */
  async show(project: ProjectId | null): Promise<void> {
    if (project !== this.project) {
      this.items = [];
      this.outcome = null;
      this.updated = null;
    }
    this.project = project;
    await this.reload();
  }

  async reload(): Promise<void> {
    const project = this.project;
    const mine = ++this.latest;
    if (!project) {
      this.loading = false;
      return;
    }
    this.loading = true;
    try {
      const { data } = await this.transport.call({ method: "review.list", params: { project } });
      if (mine !== this.latest) return;
      this.items = data;
      if (this.lastStepOnly) void this.loadSteps(data);
      // A refused action's reason stays: the reload only shows the item as it is now.
      if (this.error?.startsWith(LIST_FAILED)) this.error = null;
    } catch (err) {
      if (mine !== this.latest) return;
      this.error = `${LIST_FAILED}${message(err)}`;
    } finally {
      if (mine === this.latest) this.loading = false;
    }
  }

  /**
   * A file's diff, with the item fingerprint it was read with (workers only);
   * with `lastStep`, only what the session's latest turn changed in it.
   */
  async diff(id: ReviewId, path: string, lastStep = false): Promise<{ patch: string; fingerprint: string | null }> {
    const params = lastStep ? { id, path, last_step: true } : { id, path };
    const { data } = await this.transport.call({ method: "review.diff", params });
    return { patch: data.patch, fingerprint: data.fingerprint ?? null };
  }

  /** Whether Changes shows only `item`'s last step. */
  inLastStep(item: ReviewItem): boolean {
    return this.lastStepOnly && item.last_step === true;
  }

  /**
   * The files Changes lists for `item`: its last step's while that is shown
   * (undefined until they load), else all of them.
   */
  filesOf(item: ReviewItem): FileChange[] | undefined {
    return this.inLastStep(item) ? this.steps.get(item.id) : item.files;
  }

  /** Shows only each item's last step, or all its changes again. */
  setLastStepOnly(on: boolean): void {
    this.lastStepOnly = on;
    if (on) void this.loadSteps(this.items);
  }

  private async loadSteps(items: ReviewItem[]): Promise<void> {
    const mine = this.latest;
    const loaded = await Promise.all(
      items
        .filter((i) => i.last_step)
        .map(async (i) => {
          try {
            const { data } = await this.transport.call({ method: "review.last_step", params: { id: i.id } });
            return [i.id, data.files] as const;
          } catch {
            // Without them, the item lists all its files.
            return [i.id, i.files] as const;
          }
        }),
    );
    if (mine === this.latest) this.steps = new Map(loaded);
  }

  /** The last lines of the item's check before review. */
  async checkLog(id: ReviewId): Promise<string[]> {
    const { data } = await this.transport.call({ method: "review.check_log", params: { id } });
    return data.lines;
  }

  /**
   * What the agent's changes did to the project's tests and checks. Read once until an item
   * changes: the core reads each item's diff for it, and a task of eight agents asked for
   * eight each time it opened (tests/e2e/ux/switch.ts).
   */
  warnings(id: ReviewId): Promise<ReviewWarning[]> {
    const at = untrack(() => this.changes);
    const kept = this.warned.get(id);
    if (kept?.at === at) return kept.read;
    const read = this.transport.call({ method: "review.warnings", params: { id } }).then(({ data }) => data.warnings);
    this.warned.set(id, { at, read });
    read.catch(() => {
      if (this.warned.get(id)?.read === read) this.warned.delete(id);
    });
    return read;
  }
  private readonly warned = new Map<ReviewId, { at: number; read: Promise<ReviewWarning[]> }>();

  /** The key warning at `line` of `path` is fine: not shown again for that line in this task. */
  async keyFine(id: ReviewId, path: string, line: number): Promise<void> {
    await this.transport.call({ method: "review.key_fine", params: { id, path, line } });
  }

  /** The last few screenshots the item's agent took in its browser, without images. */
  async shots(session: SessionId): Promise<ShotInfo[]> {
    const { data } = await this.transport.call({ method: "browser.shots", params: { session } });
    return data;
  }

  /** One of them, as a `data:` URL for an `<img>`. */
  async shot(session: SessionId, id: number): Promise<string> {
    const { data } = await this.transport.call({ method: "browser.shot", params: { session, id } });
    return `data:image/png;base64,${data.png}`;
  }

  /** The last few recordings the item's agent made of its pages, without frames. */
  async recordings(session: SessionId): Promise<RecordingInfo[]> {
    const { data } = await this.transport.call({ method: "browser.recordings", params: { session } });
    return data;
  }

  /** One of them, frame by frame. */
  async recording(session: SessionId, id: number): Promise<RecordedFrame[]> {
    const { data } = await this.transport.call({ method: "browser.recording", params: { session, id } });
    return data.frames;
  }

  /**
   * Runs the project's check again for the item; its line follows the core's change.
   * With `command`, the one the person saw: it may run on this computer as them from then on.
   */
  async runCheck(id: ReviewId, command?: string): Promise<void> {
    try {
      const params = command === undefined ? { id } : { id, command };
      await this.transport.call({ method: "review.run_check", params });
    } catch (err) {
      this.error = message(err);
    }
  }

  /** Shows every item and open diff as they are now. */
  recheck(): Promise<void> {
    this.changes++;
    return this.reload();
  }

  /**
   * Keeps the changes; with `commit`, the core commits the agent's files with
   * that message. A worker's item goes with the fingerprint of the files shown
   * here, so the core refuses if they changed since the person looked.
   * Protected files land only with `includeProtected`: the person chose so.
   */
  approve(id: ReviewId, commit: string | null, includeProtected = false): Promise<boolean> {
    const fingerprint = this.items.find((i) => i.id === id)?.fingerprint ?? null;
    return this.act(id, async () => {
      const params = {
        id,
        commit,
        ...(fingerprint ? { fingerprint } : {}),
        ...(includeProtected ? { include_protected: true } : {}),
      };
      const { data } = await this.transport.call({ method: "review.approve", params });
      this.settle("approved", data, commit);
    });
  }

  /** Restores the agent's files; files changed outside the agent stay and come back as conflicts. */
  reject(id: ReviewId): Promise<boolean> {
    return this.act(id, async () => {
      const { data } = await this.transport.call({ method: "review.reject", params: { id } });
      this.settle("rejected", data);
    });
  }

  /** Puts back what the last reject of a direct session reverted; files changed since stay and come back as conflicts. */
  undoReject(id: ReviewId): Promise<boolean> {
    return this.act(id, async () => {
      const { data } = await this.transport.call({ method: "review.undo_reject", params: { id } });
      this.settle("undone", data);
    });
  }

  /**
   * Puts the copy's version over the person's for what a partly approved
   * item left. Protected files are copied only with `includeProtected`.
   */
  take(id: ReviewId, includeProtected = false): Promise<boolean> {
    return this.act(id, async () => {
      const params = { id, ...(includeProtected ? { include_protected: true } : {}) };
      const { data } = await this.transport.call({ method: "review.take", params });
      this.settle("taken", data);
    });
  }

  /** Puts back the person's versions from just before the last take. */
  undoTake(id: ReviewId): Promise<boolean> {
    return this.act(id, async () => {
      const { data } = await this.transport.call({ method: "review.undo_take", params: { id } });
      this.settle("untaken", data);
    });
  }

  /** Takes back a keep without a commit: the item is open again; a worker's copied files go back. */
  undoKeep(id: ReviewId): Promise<boolean> {
    return this.act(id, async () => {
      const { data } = await this.transport.call({ method: "review.undo_keep", params: { id } });
      this.settle("unkept", data);
    });
  }

  /** The person is done with the files a partly approved item did not copy. */
  resolve(id: ReviewId): Promise<boolean> {
    return this.act(id, async () => {
      const { data } = await this.transport.call({ method: "review.resolve", params: { id } });
      this.settle("resolved", data);
    });
  }

  /**
   * Brings the project's changes since a worker started into its worktree,
   * merged with the worker's. Files changed in the same place on both sides
   * are written, with conflict markers, only with `conflicts`.
   */
  update(id: ReviewId, conflicts = false): Promise<boolean> {
    return this.act(id, async () => {
      const params = { id, ...(conflicts ? { conflicts: true } : {}) };
      const { data } = await this.transport.call({ method: "review.update", params });
      this.items = this.items.map((i) => (i.id === data.item.id ? data.item : i));
      this.updated = { id, files: data.files, conflicts: data.conflicts, written: data.written };
    });
  }

  /**
   * Parts the person marked kept, as `id\npath\nkey` (key: `ParsedHunk.key`):
   * a mark of theirs that folds the part in Reviews and in the editor, never
   * sent. Item Keep lands the rest with them.
   */
  keptParts = $state(new Set<string>());

  /** The keys of `path`'s parts marked kept in item `id`. */
  keptIn(id: ReviewId, path: string): Set<string> {
    const prefix = `${id}\n${path}\n`;
    return new Set([...this.keptParts].filter((k) => k.startsWith(prefix)).map((k) => k.slice(prefix.length)));
  }

  /** Marks the part `key` of `path` kept, or takes the mark off. */
  toggleKept(id: ReviewId, path: string, key: string): void {
    const next = new Set(this.keptParts);
    const full = `${id}\n${path}\n${key}`;
    if (!next.delete(full)) next.add(full);
    this.keptParts = next;
  }

  /**
   * Throws one hunk of `path` away in the agent's workspace, as the diff
   * showed it. With `expected`, refused unless the worker's files are still
   * those the person looked at. The item as the discard left it, or null
   * when refused.
   */
  discardHunk(id: ReviewId, path: string, hunk: Hunk, expected?: string): Promise<ReviewItem | null> {
    const params = { id, path, hunk, ...(expected === undefined ? {} : { expected }) };
    return this.done(id, "discarded_part", { method: "review.discard_hunk", params });
  }

  /** Puts back the file of the item's last discarded hunk (`expected` as for a discard): the item then, or null when refused. */
  undoDiscard(id: ReviewId, expected?: string): Promise<ReviewItem | null> {
    const params = { id, ...(expected === undefined ? {} : { expected }) };
    return this.done(id, "undone_part", { method: "review.undo_discard", params });
  }

  private async done(
    id: ReviewId,
    action: Outcome["action"],
    request: Extract<Request, { method: "review.discard_hunk" | "review.undo_discard" }>,
  ): Promise<ReviewItem | null> {
    let item: ReviewItem | null = null;
    const ok = await this.act(id, async () => {
      const { data } = await this.transport.call(request);
      this.settle(action, data);
      item = data.item;
    });
    return ok ? item : null;
  }

  /** The same session continues with `text` and the comments on `lines`; a decided item stays decided. */
  comment(id: ReviewId, text: string, lines: LineComment[] = []): Promise<boolean> {
    return this.act(id, async () => {
      const params = { id, text, ...(lines.length > 0 ? { lines } : {}) };
      await this.transport.call({ method: "review.comment", params });
    });
  }

  /** What a pull request of the item would send; the dialog shows it. Throws what the core refused. */
  async preparePr(id: ReviewId, base: string | null = null): Promise<PrPrepared> {
    const { data } = await this.transport.call({ method: "pr.prepare", params: { id, base } });
    return data;
  }

  /**
   * Pushes what the person reviewed (`fingerprint`) and opens the pull
   * request, then asks for its checks once. Protected files go out only
   * with `includeProtected`: the person chose so. Null when refused; the
   * error is in `error`.
   */
  async createPr(
    id: ReviewId,
    draft: PrDraft,
    fingerprint: string | null,
    includeProtected = false,
  ): Promise<PullRequest | null> {
    let pr: PullRequest | null = null;
    const params = { id, draft, fingerprint, ...(includeProtected ? { include_protected: true } : {}) };
    const done = await this.act(id, async () => {
      ({ data: pr } = await this.transport.call({ method: "pr.create", params }));
    });
    if (!done) return null;
    // The item is published now: show it so, chip and all, before the dialog goes.
    await this.reload();
    void this.refreshPr(id);
    return pr;
  }

  /** Pushes the worker's new reviewed work to its pull request; protected files as for `createPr`. */
  async updatePr(id: ReviewId, includeProtected = false): Promise<boolean> {
    const fingerprint = this.items.find((i) => i.id === id)?.fingerprint ?? null;
    const params = { id, fingerprint, ...(includeProtected ? { include_protected: true } : {}) };
    const done = await this.act(id, async () => {
      await this.transport.call({ method: "pr.update", params });
    });
    if (done) void this.refreshPr(id);
    return done;
  }

  /** Asks `gh` about the pull request and its checks now. */
  refreshPr(id: ReviewId): Promise<boolean> {
    return this.act(id, async () => {
      await this.transport.call({ method: "pr.refresh", params: { id } });
    });
  }

  /** Sends a failed check's log to the worker as a comment. */
  sendLog(id: ReviewId, run: number): Promise<boolean> {
    return this.act(id, async () => {
      await this.transport.call({ method: "pr.send_log", params: { id, run } });
    });
  }

  /** Asks the worker to merge `base`, which its changes conflict with. */
  askUpdate(id: ReviewId, remote: string, base: string): Promise<boolean> {
    return this.act(id, async () => {
      await this.transport.call({ method: "pr.ask_update", params: { id, remote, base } });
    });
  }

  private async act(id: ReviewId, run: () => Promise<void>): Promise<boolean> {
    if (this.busy.includes(id)) return false;
    this.busy = [...this.busy, id];
    try {
      await run();
      this.error = null;
      return true;
    } catch (err) {
      this.error = message(err);
      // A refusal often means the item moved on (a worker's files changed
      // since the person looked): show it as it is now, diffs included.
      void this.recheck();
      return false;
    } finally {
      this.busy = this.busy.filter((b) => b !== id);
    }
  }

  /** Re-fetches once, however many changes arrive while a fetch runs. */
  private async refresh(): Promise<void> {
    if (this.inFlight) {
      this.again = true;
      return;
    }
    this.inFlight = true;
    try {
      do {
        this.again = false;
        this.changes++;
        await this.reload();
      } while (this.again);
    } finally {
      this.inFlight = false;
    }
  }

  private settle(
    action: Outcome["action"],
    { item, conflicts, restored }: { item: ReviewItem; conflicts: string[]; restored: string[] },
    commit: string | null = null,
  ): void {
    this.items = this.items.map((i) => (i.id === item.id ? item : i));
    this.outcome = { id: item.id, action, conflicts, restored, commit };
  }

  private apply(event: CoreEvent): void {
    switch (event.type) {
      // The core missed sending us events: everything may be stale.
      case "info.resync":
        void this.refresh();
        return;
      // A file changed (the person's editor, a formatter, git): an open
      // review's files and markers may have changed with it.
      case "review.changed":
      case "pr.changed":
      case "fs.changed":
      case "fs.files_changed":
        // Items of a task across repositories are in other projects too.
        if (event.data.project === this.project || this.items.some((i) => i.task_repos?.includes(event.data.project)))
          void this.refresh();
        return;
    }
  }
}

const instances = new WeakMap<Transport, ReviewInbox>();

/** The one inbox of a transport, shared by Reviews, the title bar and the task view. */
export function reviewInbox(transport: Transport): ReviewInbox {
  let inbox = instances.get(transport);
  if (!inbox) {
    inbox = new ReviewInbox(transport);
    instances.set(transport, inbox);
  }
  return inbox;
}

export function message(err: unknown): string {
  if (err instanceof CoreError) return err.error.message;
  return err instanceof Error ? err.message : String(err);
}
