// What the open task's footer shows (footer.ts), from the shared stores: the
// task's waiting request, whether its board asks the person (the questions
// themselves end the conversation, AskCards), its review
// waiting for a decision (the decision bar), and the result line of the person's last
// answer there.

import type { AgentSessions } from "../agents/sessions.svelte";
import type { ApprovalQueue } from "../approvals/queue.svelte";
import type { TaskBoards } from "../board/boards.svelte";
import type { SessionBrowsers } from "../browser/browser.svelte";
import type { ReviewInbox } from "../inbox/reviews.svelte";
import { askedInAnswer, type FooterBox, footerBox, RESULT_MS } from "./footer";
import type { OpenTask } from "./open-task.svelte";

type Stores = {
  sessions: AgentSessions;
  approvals: ApprovalQueue;
  boards: TaskBoards;
  inbox: ReviewInbox;
  /** The sites the agent browsers wait to open: the task's own is asked here as in the Coordinator's list. */
  browsers: SessionBrowsers;
};

export class SheetFooter {
  /** The person's last answer in the footer, and where the task was then. */
  #answered = $state<{ session: string; text: string; at: number; mark: string } | null>(null);
  /** Bumped when a result line has stood RESULT_MS, so the footer looks again. */
  #tick = $state(0);
  readonly #task: OpenTask;
  readonly #s: Stores;

  constructor(task: OpenTask, stores: Stores) {
    this.#task = task;
    this.#s = stores;
  }

  /** Where the open task is: a new message or another state moves it on. */
  #mark(): string {
    const current = this.#task.current;
    return `${current?.status.state}:${this.#task.messages?.length ?? 0}`;
  }

  /** The open session and its parts: what any of them waits for is the task's. */
  readonly #own = $derived.by(() => {
    const current = this.#task.current;
    return current ? new Set([current.id, ...this.#s.sessions.workers(current.id)]) : new Set<string>();
  });

  /**
   * The questions the task's board holds for the person, the first one first: cards at the end of the
   * conversation (AskCards), shown while the result line of an answer stands too.
   */
  readonly questions = $derived.by(() => {
    const task = this.#task;
    if (!task.current || !task.board) return [];
    // The lead's report asks its Needs you in the conversation already, with answer boxes.
    return this.#s.boards.openForPerson(task.board).filter((q) => !askedInAnswer(q, task.lastAnswer));
  });

  readonly box = $derived.by((): FooterBox => {
    void this.#tick;
    const task = this.#task;
    const current = task.current;
    if (!current) return { kind: "composer" };
    const own = this.#own;
    const { approvals, inbox, sessions } = this.#s;
    // Changes wait for no decision while anything of the task still works, its lead or any part (a part
    // queued to start too): the task is not done, so the composer stays until it is (needs/queue.ts).
    const works = sessions.taskUndecided(current.id);
    // A part's changes are decided in the part's own sheet: the task's says which wait there.
    const first = works ? undefined : inbox.waiting.find((i) => i.session === current.id);
    // The parts are kept together: while any of them still works, none waits for Keep all.
    const parts = works ? [] : inbox.waiting.filter((i) => i.session !== current.id && own.has(i.session));
    const answered = this.#answered?.session === current.id ? this.#answered : null;
    const questions = this.questions;
    return footerBox({
      status: current.status,
      resumable: current.resumable,
      interrupted: current.interrupted ?? false,
      idleAtQuit: current.idle_at_quit ?? false,
      approval: approvals.pending.find((r) => r.session === current.id) ?? null,
      site: this.#s.browsers.asks.find((a) => a.session === current.id) ?? null,
      // A part's request is answered in its own conversation (it opens in the centre): the task's footer says which wait.
      partsAsk: [
        ...new Set(
          approvals.pending.filter((r) => r.session !== current.id && own.has(r.session)).map((r) => r.session),
        ),
      ],
      question: questions[0] ?? null,
      signedOut: task.signedOut,
      setupFailed: task.setupFailed,
      planReady: task.planReady,
      decision: first ?? null,
      partsReview: parts,
      turnFailed: task.turnFailed,
      planWait: task.planWait,
      waitRetry: task.waitRetry,
      report: task.report !== null,
      answered,
      moved: answered !== null && answered.mark !== this.#mark(),
      now: Date.now(),
    });
  });

  /** The person answered in the footer: `text` says what that did, in the same place. */
  answer(text: string): void {
    const session = this.#task.current?.id;
    if (!session) return;
    this.#answered = { session, text, at: Date.now(), mark: this.#mark() };
    setTimeout(() => this.#tick++, RESULT_MS);
  }
}
