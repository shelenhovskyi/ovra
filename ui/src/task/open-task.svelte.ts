// The open task, apart from how it is drawn: what the person can do with the
// task that is open (reply, queue a reply for after this step, ask a side
// question) and what each control says about it. The old agents panel and the
// new task sheet both draw from this model (redesign plan, track T).

import type { Asides } from "../agents/asides.svelte";
import type { ContextDrafts } from "../agents/context.svelte";
import type { Providers } from "../agents/providers.svelte";
import type { AgentSessions } from "../agents/sessions.svelte";
import { asideQuestion } from "../agents/slash";
import { isEnded } from "../agents/status";
import type { BrowserPicks } from "../browser/picks.svelte";
import type { SessionInfo } from "../lib/protocol";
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
}
