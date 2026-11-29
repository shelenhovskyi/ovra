// An agent that reads a review item's changes in a read-only research
// session (ADR 0013), one session per press, whose answer is shown beside
// the diff: "Explain" and "Second opinion". The agent only reads; nothing
// it says keeps, discards or sends anything.

import { SvelteMap } from "svelte/reactivity";
import { agentSessions } from "../agents/sessions.svelte";
import type { AgentKind, AgentMessage, AgentStatus, CoreEvent, ReviewId, ReviewItem, SessionId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { explainedFor, MAX_EXPLAINED } from "./explain";
import { message } from "./reviews.svelte";

export type ReadingState<T> =
  /** Reading the diffs, or starting the agent. */
  | { kind: "starting"; agent: AgentKind }
  | { kind: "running"; agent: AgentKind; session: SessionId }
  /** `seen`: the item's files when it was asked (`explainedFor`). */
  | { kind: "done"; agent: AgentKind; result: T; seen: string }
  | { kind: "error"; agent: AgentKind; message: string };

/** What one kind of reading asks and how it reads the answer. */
export type Asking<T> = {
  prompt: (item: ReviewItem, task: string, patches: readonly { path: string; patch: string }[]) => string;
  /** The result in the agent's last answer; null when it said nothing usable. */
  read: (answer: string, paths: readonly string[]) => T | null;
  /** The session reads the item's own folder (`agents.start`'s `review`), not the main checkout. */
  inFolder: boolean;
};

type Run = {
  id: ReviewId;
  agent: AgentKind;
  session: SessionId | null;
  /** Events heard while `agents.start` runs, before the session's id is known. */
  early: CoreEvent[] | null;
  answer: string;
  seen: string;
  paths: string[];
};

export class Reading<T> {
  /** By review item; an item never read has none. */
  readonly states = new SvelteMap<ReviewId, ReadingState<T>>();
  private readonly runs = new Map<ReviewId, Run>();
  private readonly off: () => void;

  constructor(
    private readonly transport: Transport,
    /** A file's diff, as Reviews reads it. */
    private readonly diff: (id: ReviewId, path: string) => Promise<{ patch: string }>,
    private readonly asking: Asking<T>,
  ) {
    this.off = transport.onEvent((event) => this.apply(event));
  }

  /** Reviews goes away: running agents are stopped, starts on their way dropped. */
  dispose(): void {
    this.off();
    for (const id of [...this.runs.keys()]) this.stop(id);
  }

  state(id: ReviewId): ReadingState<T> | null {
    return this.states.get(id) ?? null;
  }

  busy(id: ReviewId): boolean {
    const kind = this.states.get(id)?.kind;
    return kind === "starting" || kind === "running";
  }

  /** Whether `item`'s files changed since its answer was written. */
  stale(item: ReviewItem): boolean {
    const state = this.states.get(item.id);
    return state?.kind === "done" && state.seen !== explainedFor(item);
  }

  /** Starts `agent` reading `item`, named `task`; does nothing while one runs for it. */
  async start(item: ReviewItem, task: string, agent: AgentKind): Promise<void> {
    if (this.busy(item.id) || !item.files.length) return;
    const run: Run = {
      id: item.id,
      agent,
      session: null,
      early: null,
      answer: "",
      seen: explainedFor(item),
      paths: item.files.map((f) => f.path),
    };
    this.runs.set(item.id, run);
    this.states.set(item.id, { kind: "starting", agent });
    const asked = item.files.slice(0, MAX_EXPLAINED);
    // A file whose diff fails is named only.
    const patches = (
      await Promise.all(
        asked.map((f) =>
          this.diff(item.id, f.path).then(
            (d) => ({ path: f.path, patch: d.patch }),
            () => null,
          ),
        ),
      )
    ).filter((p): p is { path: string; patch: string } => p !== null);
    if (!this.current(run)) return;
    run.early = [];
    let session: SessionId;
    try {
      const reply = await this.transport.call({
        method: "agents.start",
        params: {
          project: item.project,
          agent,
          mode: "research",
          prompt: this.asking.prompt(item, task, patches),
          account: null,
          // The diffs are the agent's text, not the person's: no web search to send them out.
          no_web: true,
          ...(this.asking.inFolder ? { review: item.id } : {}),
        },
      });
      session = reply.data.id;
      // Reviews shows what it says: the session stays out of the Agents list.
      agentSessions(this.transport).hide(item.project, session);
    } catch (err) {
      run.early = null;
      if (this.current(run)) this.fail(run, `The agent did not start: ${message(err)}`);
      return;
    }
    const early = run.early ?? [];
    run.early = null;
    if (!this.current(run)) {
      void this.stopSession(session);
      return;
    }
    run.session = session;
    this.states.set(item.id, { kind: "running", agent, session });
    for (const event of early) this.apply(event);
  }

  /** Stops reading `id`; nothing it found is kept. */
  stop(id: ReviewId): void {
    const run = this.runs.get(id);
    this.runs.delete(id);
    if (run?.session) void this.stopSession(run.session);
    if (this.busy(id)) this.states.delete(id);
  }

  /** Puts the answer for `id` away. */
  dismiss(id: ReviewId): void {
    if (!this.busy(id)) this.states.delete(id);
  }

  private current(run: Run): boolean {
    return this.runs.get(run.id) === run;
  }

  private apply(event: CoreEvent): void {
    if (event.type !== "agents.message" && event.type !== "agents.status") return;
    for (const r of this.runs.values()) if (r.early && r.early.length < 1000) r.early.push(event);
    const run = [...this.runs.values()].find((r) => r.session === event.data.session);
    if (!run) return;
    if (event.type === "agents.message") this.take(run, event.data.message);
    else this.status(run, event.data.status);
  }

  private status(run: Run, status: AgentStatus): void {
    if (status.state === "failed") this.fail(run, `The agent stopped: ${status.message}`);
    else if (status.state === "stopped") this.fail(run, "The agent stopped before it answered.");
  }

  private take(run: Run, msg: AgentMessage): void {
    if (msg.kind === "assistant_text" && !msg.parent) run.answer = msg.text;
    else if (msg.kind === "error") this.fail(run, `The agent stopped: ${msg.message}`);
    else if (msg.kind === "interrupted") this.fail(run, "The agent was stopped before it answered.");
    else if (msg.kind === "turn_end") {
      this.runs.delete(run.id);
      if (run.session) void this.stopSession(run.session);
      const result = this.asking.read(run.answer, run.paths);
      this.states.set(
        run.id,
        result
          ? { kind: "done", agent: run.agent, result, seen: run.seen }
          : { kind: "error", agent: run.agent, message: "The agent gave no answer." },
      );
    }
  }

  private fail(run: Run, text: string): void {
    this.runs.delete(run.id);
    if (run.session) void this.stopSession(run.session);
    this.states.set(run.id, { kind: "error", agent: run.agent, message: text });
  }

  private async stopSession(session: SessionId): Promise<void> {
    try {
      await this.transport.call({ method: "agents.stop", params: { session } });
    } catch {
      // Already ended: nothing to stop.
    }
  }
}
