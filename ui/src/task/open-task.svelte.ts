// The open task, apart from how it is drawn: what the person can do with the
// task that is open (reply, queue a reply for after this step, ask a side
// question, stop, resume, retry, go back to an earlier message) and what each
// control says about it. The old agents panel and the
// new task sheet both draw from this model (redesign plan, track T).

import type { Asides } from "../agents/asides.svelte";
import { resultText, undoneTurns } from "../agents/checkpoints";
import type { ContextDrafts } from "../agents/context.svelte";
import { signedOutError } from "../agents/errors";
import type { Providers } from "../agents/providers.svelte";
import type { AgentSessions } from "../agents/sessions.svelte";
import { type Accounts, DEFAULT_ACCOUNT } from "../agents/setup/claude-accounts.svelte";
import { asideQuestion } from "../agents/slash";
import { isBusy, isEnded } from "../agents/status";
import type { BrowserPicks } from "../browser/picks.svelte";
import type { AccountState, ProjectId, SessionId, SessionInfo } from "../lib/protocol";
import { MAX_QUEUED, type QueuedMessage } from "../lib/protocol/agents";
import { CoreError } from "../lib/transport";

/** What went wrong, in the core's words when the core said it. */
export function errorText(err: unknown): string {
  if (err instanceof CoreError) return err.error.message;
  return err instanceof Error ? err.message : String(err);
}

type OpenTaskDeps = {
  sessions: AgentSessions;
  picks: BrowserPicks;
  asides: Asides;
  drafts: ContextDrafts;
  names: Providers;
  accounts: Accounts;
  /** The session that is open, or null while none is. */
  session: () => SessionInfo | null;
  /** Puts focus in the reply box once it shows what the model put there. */
  focusReply: () => Promise<void>;
};

export class OpenTask {
  /** What the person writes to the agent. */
  reply = $state("");
  /** An action runs: the controls that start another wait. */
  busy = $state(false);
  /** Why the last action failed. */
  error = $state<string | null>(null);

  readonly #d: OpenTaskDeps;

  constructor(deps: OpenTaskDeps) {
    this.#d = deps;
  }

  get current(): SessionInfo | null {
    return this.#d.session();
  }

  /** The open session's transcript, once loaded. */
  readonly messages = $derived.by(() => {
    const id = this.current?.id;
    return id ? this.#d.sessions.transcripts.get(id) : undefined;
  });

  /** Working or waiting for an approval: a turn is in progress. */
  readonly busyAgent = $derived.by(() => {
    const state = this.current?.status.state;
    return state === "working" || state === "waiting_for_approval";
  });
  /** The agent waits for the person: a reply goes at once. */
  readonly canReply = $derived(this.current?.status.state === "idle");
  /** A turn runs, or the agent waits to start: a reply waits in its queue. */
  readonly canQueue = $derived.by(() => {
    const current = this.current;
    return current !== null && !isEnded(current.status) && current.status.state !== "idle";
  });
  /** `/btw` is offered: the agent works and can answer from a branch of its conversation. */
  readonly canAside = $derived.by(() => {
    const current = this.current;
    return this.busyAgent && current !== null && this.#d.names.info(current.agent)?.capabilities.fork === true;
  });
  /** The reply is a side question (`/btw …`), answered without stopping the agent. */
  readonly sideQuestion = $derived(this.canAside && asideQuestion(this.reply) !== null);
  /** As many replies wait as the core holds. */
  readonly queueFull = $derived((this.current?.queue?.length ?? 0) >= MAX_QUEUED);

  /** The reply box's button: what it says, what it does, and whether it can now. */
  readonly sendLabel = $derived(this.sideQuestion ? "Ask now" : this.canQueue ? "Send after this step" : "Send");
  readonly sendTitle = $derived.by(() => {
    const current = this.current;
    if (!current) return undefined;
    const name = this.#d.names.name(current.agent);
    if (this.sideQuestion) return `${name} answers without stopping`;
    return this.canQueue ? `Waits until ${name} finishes this step, then sends` : undefined;
  });
  readonly canSend = $derived.by(() => {
    const id = this.current?.id;
    if (!id) return false;
    if (this.sideQuestion) return !!asideQuestion(this.reply) && !this.#d.asides.answering(id);
    return (
      !this.busy &&
      (this.canReply || (this.canQueue && !this.queueFull)) &&
      this.reply.trim() !== "" &&
      this.#d.drafts.unconfirmed(id).length === 0
    );
  });
  /** Said beside the button while no more replies can wait. */
  readonly queueLine = $derived(!this.canReply && this.queueFull ? `${MAX_QUEUED} messages wait already` : "");

  /** Runs `action` unless another runs; its failure becomes `error`. */
  async run(action: () => Promise<void>): Promise<void> {
    if (this.busy) return;
    this.busy = true;
    this.error = null;
    try {
      await action();
    } catch (err) {
      this.error = errorText(err);
    } finally {
      this.busy = false;
    }
  }

  /** A side question, a reply now, or a reply after this step, by the agent's state. */
  send(): Promise<void> {
    const id = this.current?.id;
    const body = this.reply.trim();
    if (!id || !body) return Promise.resolve();
    if (this.sideQuestion) {
      const question = asideQuestion(body) ?? "";
      // One at a time; @-context does not go with it.
      if (!question || this.#d.asides.answering(id)) return Promise.resolve();
      // Answered beside the turn, which goes on; the session never sees it.
      this.reply = "";
      void this.#d.asides.ask(id, question);
      return Promise.resolve();
    }
    const { drafts, picks, sessions } = this.#d;
    if (drafts.unconfirmed(id).length > 0) {
      this.error = "Choose Send anyway or remove the marked item first.";
      return Promise.resolve();
    }
    const queue = this.canQueue;
    return this.run(async () => {
      if (queue) {
        // It waits for the turn to end; picks go with the next message sent.
        await sessions.queue(id, body, drafts.items(id));
      } else {
        // The session's next message carries the picks.
        await picks.attach(id);
        await sessions.send(id, body, drafts.items(id));
      }
      this.reply = "";
      drafts.clear(id);
    });
  }

  /** A queued message back in the reply box, out of the queue. */
  editQueued(message: QueuedMessage): Promise<void> {
    const id = this.current?.id;
    if (!id) return Promise.resolve();
    return this.run(async () => {
      await this.#d.sessions.unqueue(id, message.id);
      this.reply = this.reply.trim() ? `${this.reply.trimEnd()}\n\n${message.text}` : message.text;
      await this.#d.focusReply();
    });
  }

  /** A queued message out of the queue, unsent. */
  removeQueued(message: QueuedMessage): Promise<void> {
    const id = this.current?.id;
    if (!id) return Promise.resolve();
    return this.run(() => this.#d.sessions.unqueue(id, message.id));
  }

  /** The plan is good: the agent may change files now. */
  approvePlan(): Promise<void> {
    const id = this.current?.id;
    if (!id) return Promise.resolve();
    return this.run(() => this.#d.sessions.approvePlan(id));
  }

  /** Running, or a task whose parts still run: a Done session has nothing to stop, Archive ends it. */
  readonly stoppable = $derived.by(() => {
    const current = this.current;
    return current !== null && !isEnded(current.status) && this.#d.sessions.status(current.id) !== "Done";
  });

  /** Stops the agent's step; the session waits for the person. */
  interrupt(id: SessionId): Promise<void> {
    return this.run(() => this.#d.sessions.interrupt(id));
  }

  /** Ends the session, or takes a waiting one out of line. */
  stop(id: SessionId): Promise<void> {
    return this.run(() => this.#d.sessions.stop(id));
  }

  /** An ended session goes on with the reply as its next message. */
  resume(): Promise<void> {
    const id = this.current?.id;
    const body = this.reply.trim();
    if (!id || !body) return Promise.resolve();
    return this.run(async () => {
      await this.#d.sessions.resume(id, body);
      this.reply = "";
    });
  }

  /** Continues what Ovra's quit cut off: `id`, or all of the project's; says why any could not. */
  resumeInterrupted(project: ProjectId, id?: SessionId): Promise<void> {
    const { sessions } = this.#d;
    return this.run(async () => {
      const left = await sessions.resumeInterrupted(project, id);
      if (left.length > 0) this.error = left.map((l) => `${sessions.name(l.session)}: ${l.reason}`).join("\n");
    });
  }

  /** The open session cannot go on: its account is signed out. */
  readonly signedOut = $derived(this.current ? signedOutError(this.current.status, this.messages) : null);

  /** A signed-in account to start over with, other than the one that failed. */
  readonly fallback = $derived.by((): AccountState | undefined => {
    const current = this.current;
    // A Split-into-parts worker is not started again on its own: that would make
    // it a new solo task outside its coordinator's. Its task is retried from the coordinator.
    const role = current ? this.#d.sessions.roles.get(current.id) : undefined;
    if (role?.kind === "worker" && role.coordinator !== null) return undefined;
    const ready = this.#d.accounts.signedIn;
    return ready && ready.account.id !== (current?.account ?? DEFAULT_ACCOUNT) ? ready : undefined;
  });

  /** What the person last asked, to ask again after a turn that ended in an error. */
  readonly lastAsk = $derived.by(() => {
    const found = [...(this.messages ?? [])].reverse().find((m) => m.kind === "user_text" && m.from === "person");
    return found?.kind === "user_text" ? found.text : null;
  });

  /** Retry on the error that ended the turn: the last request again, as a reply or by resuming. */
  readonly retryTurn = $derived.by(() => {
    const id = this.current?.id;
    const body = this.lastAsk;
    if (!id || !body || this.signedOut || this.busy) return undefined;
    const { sessions } = this.#d;
    if (this.canReply) return () => void this.run(() => sessions.send(id, body));
    if (this.current?.resumable) return () => void this.run(() => sessions.resume(id, body));
    return undefined;
  });

  /**
   * Going back to an earlier turn (`docs/specs/checkpoints.md`): for direct
   * sessions only, not a task's coordinator, and while a box takes the
   * message back.
   */
  readonly goesBack = $derived.by(() => {
    const current = this.current;
    return (
      current !== null &&
      current.mode === "direct" &&
      !this.#d.sessions.roles.has(current.id) &&
      (!isEnded(current.status) || current.resumable)
    );
  });
  /** The open session's turns that can be gone back to, as last asked. */
  #checkpoints = $state<{ session: SessionId; turns: Set<number> } | null>(null);
  readonly checkpoints = $derived(
    this.#checkpoints && this.#checkpoints.session === this.current?.id ? this.#checkpoints.turns : undefined,
  );

  /** Asks for the turns again: the panel calls it whenever a turn ends (a new checkpoint, or an old one dropped). */
  watchCheckpoints(): void {
    const current = this.current;
    const id = this.goesBack ? current?.id : undefined;
    if (!id || !current || isBusy(current.status)) return;
    void this.messages?.length;
    void this.#d.sessions.checkpoints(id).then((turns) => {
      if (this.current?.id === id) this.#checkpoints = { session: id, turns };
    });
  }

  /** What the last go-back or its undo did, until the transcript moves on. */
  #wentBack = $state<{ session: SessionId; text: string; at: number } | null>(null);
  readonly wentBackLine = $derived.by(() => {
    const went = this.#wentBack;
    return went && went.session === this.current?.id && went.at === (this.messages?.length ?? 0) ? went.text : null;
  });
  /** The turns a go-back set aside, while Undo can bring them back. */
  readonly undone = $derived(
    this.current
      ? undoneTurns(this.messages ?? [], this.current.undone_from, this.current.can_undo_go_back ?? false)
      : null,
  );

  /** Sets the files back to before `turn`; its message `text` comes back to the box unless a draft is there. */
  goBack(turn: number, text: string): Promise<void> {
    const id = this.current?.id;
    if (!id) return Promise.resolve();
    return this.run(async () => {
      const { restored, conflicts } = await this.#d.sessions.goBack(id, turn);
      this.#wentBack = { session: id, text: resultText(restored, conflicts, false), at: this.messages?.length ?? 0 };
      if (!this.reply.trim()) this.reply = text;
      await this.#d.focusReply();
    });
  }

  undoGoBack(): Promise<void> {
    const id = this.current?.id;
    if (!id) return Promise.resolve();
    return this.run(async () => {
      const { restored, conflicts } = await this.#d.sessions.undoGoBack(id);
      this.#wentBack = { session: id, text: resultText(restored, conflicts, true), at: this.messages?.length ?? 0 };
    });
  }
}
