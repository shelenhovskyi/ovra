// The review of the task open in the sheet (docs/specs/redesign-board.md,
// R1 to R4b): the Review tab and the decision bar in the sheet's footer
// draw this one object, so the file in view, the line comments and the
// protected-file looks are the same in both. One per sitting: closing the
// sheet drops what was seen of protected files, as Reviews did. In the list
// window the centre's dock, the side and the side's overlay each show the
// same task: they share one through `openReview`, so what one asks for
// (Explain, a second opinion, line comments) shows in the others.
//
// Nothing here keeps, discards or sends on its own: every action is one
// call made for a person's press, through the shared `ReviewInbox`.

import { SvelteMap } from "svelte/reactivity";
import { plainLog } from "../inbox/describe";
import { Explainer } from "../inbox/explain.svelte";
import { commentsAfterDiscard } from "../inbox/hunks";
import { ProtectedLooks } from "../inbox/protected.svelte";
import { Reading } from "../inbox/reading.svelte";
import { keepAllWaits } from "../inbox/repos";
import type { ReviewInbox } from "../inbox/reviews.svelte";
import { type Opinion, opinionPrompt, readOpinion } from "../inbox/second-opinion";
import type { AgentMessage, Hunk, LineComment, ProjectId, ReviewId, ReviewItem, SessionId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { type ReviewFile, stepFrom, type TaskReview, taskItems, taskReview } from "./model";
import { type ReviewReads, reviewReads } from "./read.svelte";
import { type ReviewSummary, reviewSummary } from "./summary";

/** A line comment, with the item of the file it is on. */
export type Comment = LineComment & { item: ReviewId };

/** One part of a split task, in the order the side shows them (docs/specs/keep-all-parts.md). */
export type Part = { session: SessionId; name: string; working: boolean };

/** The read-only agents that read a review for the person (ADR 0013). */
export type Readers = { explain: Explainer; opinion: Reading<Opinion> };

/** At most this many lines of a failed check's output go with "Ask the agent to fix it". */
const LOG_LINES = 40;

/** The reviews `openReview` handed out, per inbox and task, with how many places hold each. */
const shared = new WeakMap<ReviewInbox, Map<SessionId, { review: OpenReview; users: number }>>();

/** How many line comments wait unsent in each session's review, per inbox: a task's bar counts its parts'. */
const unsent = new WeakMap<ReviewInbox, SvelteMap<SessionId, number>>();

function unsentOf(inbox: ReviewInbox): SvelteMap<SessionId, number> {
  let map = unsent.get(inbox);
  if (!map) {
    map = new SvelteMap();
    unsent.set(inbox, map);
  }
  return map;
}

/**
 * The one open review of `session`'s changes for every place that shows
 * them at once; each place calls `close()` once when it lets go.
 */
export function openReview(
  inbox: ReviewInbox,
  session: SessionId,
  transcript: (session: SessionId) => readonly AgentMessage[] = () => [],
  parts?: () => Part[],
): OpenReview {
  let bySession = shared.get(inbox);
  if (!bySession) {
    bySession = new Map();
    shared.set(inbox, bySession);
  }
  const held = bySession.get(session);
  if (held) {
    held.users += 1;
    if (parts) held.review.parts = parts;
    return held.review;
  }
  const review = new OpenReview(inbox, session, transcript);
  if (parts) review.parts = parts;
  bySession.set(session, { review, users: 1 });
  return review;
}

export class OpenReview {
  #comments = $state<Comment[]>([]);
  /** Line comments not sent yet; "Ask for changes" sends them. */
  get comments(): Comment[] {
    return this.#comments;
  }
  set comments(list: Comment[]) {
    this.#comments = list;
    unsentOf(this.inbox).set(this.session, list.length);
  }
  /** Words for the "Ask for changes" box that something else put there (a second opinion's problem); the bar takes them. */
  toAsk = $state<string | null>(null);
  /** What the last decision did, in words; shown where its buttons were. */
  said = $state<string | null>(null);
  /** Repository names, for a task across several. */
  private names = $state(new Map<ProjectId, string>());
  private readonly looks = new Map<ReviewId, ProtectedLooks>();
  /** "Explain" and "Second opinion" (under More), once either was asked for; their answers show in the Summary. */
  readers = $state<Readers | null>(null);
  /**
   * A split task's parts: its review is theirs, decided together with Keep
   * all (docs/specs/keep-all-parts.md). Unset for any other task.
   */
  parts: (() => Part[]) | null = null;
  /** The part Keep all stopped at: it needs its own decision, on its own page. */
  stuck = $state<SessionId | null>(null);

  constructor(
    readonly inbox: ReviewInbox,
    /** The task, or the part of it, whose changes these are. */
    readonly session: SessionId,
    /** An agent's messages: the task's, or a part's. */
    private readonly transcript: (session: SessionId) => readonly AgentMessage[] = () => [],
    private readonly reads: ReviewReads = reviewReads(),
  ) {}

  /** The task's items, one per repository, the main one first; a split task's are its parts', in their order. */
  get items(): ReviewItem[] {
    const parts = this.parts?.() ?? [];
    if (parts.length === 0) return taskItems(this.session, this.inbox.items);
    return parts.flatMap((p) => taskItems(p.session, this.inbox.items));
  }

  /** Whether this is a split task's review of its parts. */
  get split(): boolean {
    return (this.parts?.() ?? []).length > 0;
  }

  get list(): TaskReview {
    return taskReview(this.items, (i) => this.nameOf(i));
  }

  /** What heads `item`: its part, or its repository. */
  nameOf(item: ReviewItem): string {
    const part = this.parts?.().find((p) => p.session === item.session);
    return part ? part.name : this.name(item.project);
  }

  get summary(): ReviewSummary {
    return reviewSummary(this.items, this.transcript);
  }

  /** The messages of the agent behind `item`, for telling which of its steps wrote a part of a file. */
  messagesOf(item: ReviewItem): readonly AgentMessage[] {
    return this.transcript(item.session);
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

  /**
   * Whether the changes, as they are now, were on screen: "Show changes"
   * stands beside Keep until they were, and Keep and commit waits for it.
   * Whatever draws the list says so with
   * `sawChanges`.
   */
  get shown(): boolean {
    if (this.split) return this.unseenPart === null;
    return this.reads.wereShown(this.session, this.list.files);
  }

  /** The first part whose changes wait and were not on screen in its own review; null when all were. */
  get unseenPart(): SessionId | null {
    for (const item of this.open) {
      const files = taskReview([item], (i) => i.project).files;
      if (!this.reads.wereShown(item.session, files)) return item.session;
    }
    return null;
  }

  /** The list of changes is on screen. */
  sawChanges(): void {
    this.reads.sawChanges(this.session, this.list.files);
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

  /** Marks `file` (the file in view by default) read, or not read. */
  toggleRead(file: ReviewFile | null = this.file): void {
    if (file) this.reads.mark(this.session, file, !this.read.has(file.key));
  }

  /** The protected-file looks of `item` in this sitting. */
  looksAt(item: ReviewItem): ProtectedLooks {
    // A split task's part shows its files in its own review (the side, Look's Changes): what was seen there counts here.
    const own = item.session === this.session ? undefined : shared.get(this.inbox)?.get(item.session)?.review;
    if (own) return own.looksAt(item);
    let looks = this.looks.get(item.id);
    if (!looks) {
      looks = new ProtectedLooks();
      this.looks.set(item.id, looks);
    }
    return looks;
  }

  /** The readers, started on first use. */
  readersFor(transport: Transport): Readers {
    if (!this.readers) {
      const diff = (id: ReviewId, path: string) => this.inbox.diff(id, path);
      this.readers = {
        explain: new Explainer(transport, diff),
        opinion: new Reading<Opinion>(transport, diff, { prompt: opinionPrompt, read: readOpinion, inFolder: true }),
      };
    }
    return this.readers;
  }

  /** The sheet closed: readers still at work are stopped. A shared review stops them when its last user closes it. */
  close(): void {
    const bySession = shared.get(this.inbox);
    const held = bySession?.get(this.session);
    if (held?.review === this) {
      held.users -= 1;
      if (held.users > 0) return;
      bySession?.delete(this.session);
    }
    this.readers?.explain.dispose();
    this.readers?.opinion.dispose();
    this.readers = null;
  }

  /** The branch of the main repository Keep adds to; null until read, or detached. */
  branch = $state<string | null>(null);
  /** Whether the main repository has somewhere to push to. */
  remote = $state(false);

  /** Reads the repositories' names (for a task across several) and the main one's branch. */
  async load(transport: Transport): Promise<void> {
    const main = this.items[0]?.project;
    const named = this.items.length < 2 || this.items.every((i) => this.names.has(i.project));
    const [projects, status] = await Promise.allSettled([
      named ? Promise.resolve(null) : transport.call({ method: "projects.list" }),
      main ? transport.call({ method: "git.status", params: { project: main } }) : Promise.resolve(null),
    ]);
    // Without names the ids show; without git, Keep's line names no branch.
    if (projects.status === "fulfilled" && projects.value)
      this.names = new Map(projects.value.data.map((p) => [p.id, p.name]));
    if (status.status === "fulfilled" && status.value?.type === "git.status") {
      this.branch = status.value.data.branch;
      this.remote = Boolean(status.value.data.upstream ?? status.value.data.publish_to);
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
    if (this.split) {
      if (this.keepAllWaits === null) return open;
      // A part that needs its own decision (protected files, a failed check) is decided here as on its own page,
      // the only part left, else the first such one; Keep all waits while a part works or a check runs.
      if ((this.parts?.() ?? []).some((p) => p.working && open.some((i) => i.session === p.session))) return [];
      if (open.some((i) => i.check?.state === "running")) return [];
      const own = (i: ReviewItem) => i.check?.state === "failed" || i.files.some((f) => f.protected);
      const one = open.length === 1 ? open[0] : open.find(own);
      return one ? [one] : [];
    }
    if (open.length < 2 || this.keepAllWaits === null) return open;
    const shown = this.file?.item.id;
    const one = open.find((i) => i.id === shown) ?? open[0];
    return one ? [one] : [];
  }

  /** Why Keep cannot keep every repository at once; null when it can. */
  get keepAllWaits(): string | null {
    const open = this.open;
    if (this.split) {
      const working = (this.parts?.() ?? []).filter((p) => p.working && open.some((i) => i.session === p.session));
      if (working.length > 0) return `Keep all waits for ${working.map((p) => p.name).join(", ")}: still working.`;
      return keepAllWaits(open, (i) => this.nameOf(i), "agent");
    }
    return open.length < 2 ? null : keepAllWaits(open, (i) => this.name(i.project));
  }

  /** Protected files Keep leaves out, or waits for, until the person looked at and ticked them. */
  protectedWaits(item: ReviewItem): boolean {
    const looks = this.looksAt(item);
    return looks.directWaits(item) || (looks.includable(item).length > 0 && !looks.ticked(item));
  }

  /** The reviews of this task's parts, as their own places opened them (each part's side chat). */
  private partReviews(): OpenReview[] {
    const held = shared.get(this.inbox);
    return (this.parts?.() ?? []).flatMap((p) => {
      const review = p.session === this.session ? undefined : held?.get(p.session)?.review;
      return review ? [review] : [];
    });
  }

  /** Whom Ask for changes writes to, as its form says it: a part of a split task, or the task. */
  get askTo(): string {
    const item = this.file?.item ?? this.items[0];
    const part = item && item.session !== this.session ? this.parts?.().find((p) => p.session === item.session) : null;
    return part ? `To agent ${part.name}` : "To the task";
  }

  /** Line comments not sent yet, here and on the task's parts: Keep waits for them (owner, 2026-12-05). */
  get unsent(): number {
    const each = unsentOf(this.inbox);
    const parts = (this.parts?.() ?? []).filter((p) => p.session !== this.session);
    return this.comments.length + parts.reduce((n, p) => n + (each.get(p.session) ?? 0), 0);
  }

  async keep(): Promise<boolean> {
    const keeps = this.keeps;
    if (keeps.length === 0 || this.busy || this.unsent > 0) return false;
    if (this.split && this.keepAllWaits === null) return this.keepParts(keeps);
    const conflicts: string[] = [];
    for (const item of keeps) {
      const looks = this.looksAt(item);
      // A direct item's protected files are already on disk: the core refuses Keep without them.
      if (looks.directWaits(item)) return false;
      if (!(await this.inbox.approve(item.id, null, looks.included(item)))) return false;
      const left = this.inbox.outcome?.id === item.id ? this.inbox.outcome.conflicts : [];
      conflicts.push(...left);
    }
    const rest = this.open.length;
    const unit = this.split ? "agent" : "repository";
    const kept =
      rest > 0
        ? `Kept ${keeps.map((i) => this.nameOf(i)).join(", ")}. ${rest === 1 ? `1 ${unit} waits` : `${rest} ${unit === "agent" ? "agents" : "repositories"} wait`}.`
        : `${keptWhere(this.branch)}${this.remote ? " To push it, use More." : ""}`;
    this.said = conflicts.length > 0 ? `${kept} Left for you to merge: ${conflicts.join(", ")}.` : kept;
    return true;
  }

  /**
   * Keep all of a split task: each part in turn, in the side's order. The
   * core merges each with what the parts before it put in the project; a part
   * it cannot merge stops the rest, and what was kept stays kept.
   */
  private async keepParts(parts: ReviewItem[]): Promise<boolean> {
    const kept: string[] = [];
    const left: string[] = [];
    this.stuck = null;
    for (const item of parts) {
      // A part whose work was already in the project, the core closes by
      // itself meanwhile (after the part before it landed the same lines).
      if (!(await this.inbox.approve(item.id, null, false)) && !(await this.closedMeanwhile(item))) {
        this.stuck = item.session;
        const done = kept.length > 0 ? `Kept ${kept.join(", ")}. ` : "";
        this.said = `${done}${this.nameOf(item)} needs its own decision.`;
        return kept.length > 0;
      }
      if (this.inbox.outcome?.id === item.id) left.push(...this.inbox.outcome.conflicts);
      kept.push(this.nameOf(item));
    }
    const all = parts.length === 1 ? "Kept." : `Kept the work of all ${parts.length} agents.`;
    this.said = left.length > 0 ? `${all} Left for you to merge: ${left.join(", ")}.` : all;
    return true;
  }

  /** Whether a refused Keep of `item` found it kept already: nothing is left to decide. */
  private async closedMeanwhile(item: ReviewItem): Promise<boolean> {
    await this.inbox.recheck();
    const now = this.inbox.items.find((i) => i.id === item.id);
    if (now?.state !== "approved") return false;
    this.inbox.error = null;
    return true;
  }

  async discard(): Promise<boolean> {
    const open = this.open;
    if (open.length === 0 || this.busy) return false;
    for (const item of open) if (!(await this.inbox.reject(item.id))) return false;
    this.comments = [];
    // A task's copy keeps the work for a day (`review.undo_reject`); the person's folder until the next decision.
    this.said = "Discarded. Undo is beside “Discarded” at the top.";
    return true;
  }

  /** Sends `text` and the line comments to the agent; the person stays where they are. */
  async ask(text: string): Promise<boolean> {
    const item = this.file?.item ?? this.items[0];
    if (!item || this.busy || (!text.trim() && this.unsent === 0)) return false;
    const lines = this.comments.map(({ item: _, ...c }) => c);
    if ((text.trim() || lines.length > 0) && !(await this.inbox.comment(item.id, text.trim(), lines))) return false;
    this.comments = [];
    // A part's own comments go to that part.
    for (const part of this.partReviews()) if (part.comments.length > 0 && !(await part.ask(""))) return false;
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
    const can = this.items.filter(
      (i) => (i.state === "approved" && i.can_undo_keep) || (i.state === "rejected" && i.can_undo),
    );
    if (!this.split) return can;
    // A split task's Undo takes back every part it decided or none, the last in the side's order first.
    const decided = this.items.filter(
      (i) => i.state === "approved" || i.state === "partly_approved" || i.state === "rejected",
    );
    return can.length === decided.length ? can.reverse() : [];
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

/** Where a keep without a commit put the changes; Undo beside "Kept" lasts until they are committed. */
export function keptWhere(branch: string | null): string {
  return `Kept. In your folder${branch ? ` on ${branch}` : ""}, not committed yet.`;
}
