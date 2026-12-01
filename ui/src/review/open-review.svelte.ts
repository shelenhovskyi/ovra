// The review of the task open in the sheet (docs/specs/redesign-board.md,
// R1 to R4b): the Review tab and the decision bar in the sheet's footer
// draw this one object, so the file in view, the line comments and the
// protected-file looks are the same in both. One per sitting: closing the
// sheet drops what was seen of protected files, as Reviews did.
//
// Nothing here keeps, discards or sends on its own: every action is one
// call made for a person's press, through the shared `ReviewInbox`.

import { plainLog } from "../inbox/describe";
import { commentsAfterDiscard } from "../inbox/hunks";
import { ProtectedLooks } from "../inbox/protected.svelte";
import { keepAllWaits } from "../inbox/repos";
import type { ReviewInbox } from "../inbox/reviews.svelte";
import type { AgentMessage, Hunk, LineComment, ProjectId, ReviewId, ReviewItem, SessionId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { type ReviewFile, stepFrom, type TaskReview, taskItems, taskReview } from "./model";
import { type ReviewReads, reviewReads } from "./read.svelte";
import { type ReviewSummary, reviewSummary } from "./summary";

/** A line comment, with the item of the file it is on. */
export type Comment = LineComment & { item: ReviewId };

/** At most this many lines of a failed check's output go with "Ask the agent to fix it". */
const LOG_LINES = 40;

export class OpenReview {
  /** Line comments not sent yet; "Ask for changes" sends them. */
  comments = $state<Comment[]>([]);
  /** What the last decision did, in words; shown where its buttons were. */
  said = $state<string | null>(null);
  /** Repository names, for a task across several. */
  private names = $state(new Map<ProjectId, string>());
  private readonly looks = new Map<ReviewId, ProtectedLooks>();

  constructor(
    readonly inbox: ReviewInbox,
    /** The task, or the part of it, whose changes these are. */
    readonly session: SessionId,
    private readonly transcript: () => readonly AgentMessage[] = () => [],
    private readonly reads: ReviewReads = reviewReads(),
  ) {}

  /** The task's items, one per repository, the main one first. */
  get items(): ReviewItem[] {
    return taskItems(this.session, this.inbox.items);
  }

  get list(): TaskReview {
    return taskReview(this.items, (p) => this.names.get(p) ?? p);
  }

  get summary(): ReviewSummary {
    return reviewSummary(this.items, this.transcript());
  }

  /** The agent's messages, for telling which of its steps wrote a part of a file. */
  get messages(): readonly AgentMessage[] {
    return this.transcript();
  }

  /** The file in view; null shows the summary. */
  get file(): ReviewFile | null {
    const key = this.reads.place(this.session).file;
    return this.list.files.find((f) => f.key === key) ?? null;
  }

  get scroll(): number {
    return this.reads.place(this.session).scroll;
  }

  /** The keys of the files marked read. */
  get read(): Set<string> {
    return this.reads.readIn(this.session, this.list.files);
  }

  /** Shows the file `key`, or the summary for null. */
  show(key: string | null): void {
    this.reads.show(this.session, key);
  }

  scrolled(top: number): void {
    this.reads.scrolled(this.session, top);
  }

  /** Goes to the next (1) or previous (-1) file; from the summary, Next is the first file. */
  step(by: 1 | -1): void {
    const to = stepFrom(this.list, this.file?.key ?? null, by);
    if (to) this.show(to.key);
    else if (by === -1 && this.file) this.show(null);
  }

  /** Marks the file in view read, or not read. */
  toggleRead(): void {
    const file = this.file;
    if (file) this.reads.mark(this.session, file, !this.read.has(file.key));
  }

  /** The protected-file looks of `item` in this sitting. */
  looksAt(item: ReviewItem): ProtectedLooks {
    let looks = this.looks.get(item.id);
    if (!looks) {
      looks = new ProtectedLooks();
      this.looks.set(item.id, looks);
    }
    return looks;
  }

  /** Reads the repositories' names once a task has several. */
  async loadNames(transport: Transport): Promise<void> {
    if (this.items.length < 2 || this.items.every((i) => this.names.has(i.project))) return;
    try {
      const { data } = await transport.call({ method: "projects.list" });
      this.names = new Map(data.map((p) => [p.id, p.name]));
    } catch {
      // Without names the ids show.
    }
  }

  name(project: ProjectId): string {
    return this.names.get(project) ?? project;
  }

  /** Items that wait for Keep or Discard. */
  get open(): ReviewItem[] {
    return this.items.filter((i) => i.state === "open" || i.state === "published");
  }

  get busy(): boolean {
    return this.items.some((i) => this.inbox.busy.includes(i.id));
  }

  /**
   * The items Keep keeps: all open ones together, or, when one of them needs
   * its own decision (a check running or failed, protected files), only the
   * one of the file in view (else the first).
   */
  get keeps(): ReviewItem[] {
    const open = this.open;
    if (open.length < 2 || this.keepAllWaits === null) return open;
    const shown = this.file?.item.id;
    const one = open.find((i) => i.id === shown) ?? open[0];
    return one ? [one] : [];
  }

  /** Why Keep cannot keep every repository at once; null when it can. */
  get keepAllWaits(): string | null {
    const open = this.open;
    return open.length < 2 ? null : keepAllWaits(open, (p) => this.name(p));
  }

  /** Protected files Keep leaves out, or waits for, until the person looked at and ticked them. */
  protectedWaits(item: ReviewItem): boolean {
    const looks = this.looksAt(item);
    return looks.directWaits(item) || (looks.includable(item).length > 0 && !looks.ticked(item));
  }

  async keep(): Promise<boolean> {
    const keeps = this.keeps;
    if (keeps.length === 0 || this.busy) return false;
    for (const item of keeps) {
      const looks = this.looksAt(item);
      // A direct item's protected files are already on disk: the core refuses Keep without them.
      if (looks.directWaits(item)) return false;
      if (!(await this.inbox.approve(item.id, null, looks.included(item)))) return false;
    }
    const rest = this.open.length;
    this.said =
      rest > 0
        ? `Kept ${keeps.map((i) => this.name(i.project)).join(", ")}. ${rest === 1 ? "1 repository waits" : `${rest} repositories wait`}.`
        : "Kept. Undo is beside “Kept” at the top; to upload it, use More.";
    return true;
  }

  /** Whether Discard can be taken back afterwards: a task in the person's folder can. */
  get discardUndoes(): boolean {
    return this.open.every((i) => i.mode === "direct");
  }

  async discard(): Promise<boolean> {
    const open = this.open;
    if (open.length === 0 || this.busy) return false;
    for (const item of open) if (!(await this.inbox.reject(item.id))) return false;
    this.comments = [];
    this.said = this.discardUndoes ? "Discarded. Undo is beside “Discarded” at the top." : "Discarded.";
    return true;
  }

  /** Sends `text` and the line comments to the agent; the person stays where they are. */
  async ask(text: string): Promise<boolean> {
    const item = this.file?.item ?? this.items[0];
    if (!item || this.busy || (!text.trim() && this.comments.length === 0)) return false;
    const lines = this.comments.map(({ item: _, ...c }) => c);
    if (!(await this.inbox.comment(item.id, text.trim(), lines))) return false;
    this.comments = [];
    this.said = "Sent to the agent.";
    return true;
  }

  /** The failed check's command and output, for "Ask the agent to fix it". */
  async fixText(): Promise<string> {
    const failed = this.items.find((i) => i.check?.state === "failed");
    if (!failed?.check) return "";
    let log = "";
    try {
      const lines = await this.inbox.checkLog(failed.id);
      log = plainLog(lines.slice(-LOG_LINES));
    } catch {
      // The agent can run the check itself.
    }
    const head = `The check \`${failed.check.command}\` failed. Fix it, then run it again.`;
    return log ? `${head}\n\nIts last lines:\n\n\`\`\`\n${log}\n\`\`\`` : head;
  }

  async fix(): Promise<boolean> {
    return this.ask(await this.fixText());
  }

  /** What Undo would take back, if anything. */
  get undoable(): ReviewItem[] {
    return this.items.filter(
      (i) => (i.state === "approved" && i.can_undo_keep) || (i.state === "rejected" && i.can_undo),
    );
  }

  async undo(): Promise<boolean> {
    const items = this.undoable;
    if (items.length === 0 || this.busy) return false;
    for (const item of items) {
      const done = item.state === "approved" ? this.inbox.undoKeep(item.id) : this.inbox.undoReject(item.id);
      if (!(await done)) return false;
    }
    this.said = null;
    return true;
  }

  comment(item: ReviewItem, comment: LineComment): void {
    this.comments = [...this.comments, { ...comment, item: item.id }];
  }

  uncomment(item: ReviewItem, comment: LineComment): void {
    this.comments = this.comments.filter(
      (c) => !(c.item === item.id && c.path === comment.path && c.line === comment.line && !c.old === !comment.old),
    );
  }

  /** Throws one part of a file away in the agent's work; comments on its lines go with it. */
  async discardPart(item: ReviewItem, path: string, hunk: Hunk): Promise<void> {
    if (!(await this.inbox.discardHunk(item.id, path, hunk))) return;
    const mine = this.comments.filter((c) => c.item === item.id);
    const others = this.comments.filter((c) => c.item !== item.id);
    // The comments keep their item: only their lines move.
    this.comments = [...others, ...(commentsAfterDiscard(mine, path, hunk) as Comment[])];
  }

  commentsOn(item: ReviewItem, path: string): LineComment[] {
    return this.comments.filter((c) => c.item === item.id && c.path === path);
  }
}
