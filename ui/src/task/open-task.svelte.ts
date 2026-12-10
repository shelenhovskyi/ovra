// The open task, apart from how it is drawn: what the person can do with the
// task that is open (reply, queue a reply for after this step, ask a side
// question, stop, resume, retry, go back to an earlier message), its parts
// and research results, and what each control says about it. The old agents panel and the
// new task sheet both draw from this model (redesign plan, track T).

import { SvelteMap } from "svelte/reactivity";
import { type Asides, asides } from "../agents/asides.svelte";
import { resultText, undoneTurns } from "../agents/checkpoints";
import { type ContextDrafts, contextDrafts } from "../agents/context.svelte";
import { signedOutError, turnError } from "../agents/errors";
import { trimText } from "../agents/inline";
import { itemPrompt } from "../agents/items";
import { type Providers, providers } from "../agents/providers.svelte";
import { clipQuote, splitQuote, withQuote } from "../agents/quote";
import { quotes } from "../agents/quotes.svelte";
import { REPORT_DIR, reportFile, reportOf, reportPath } from "../agents/report";
import { answerScaffold, needsQuestions, readyItems } from "../agents/sections";
import { viewItems } from "../agents/sees.svelte";
import { type AgentSessions, agentSessions } from "../agents/sessions.svelte";
import { type Accounts, claudeAccounts, DEFAULT_ACCOUNT } from "../agents/setup/claude-accounts.svelte";
import { asideQuestion } from "../agents/slash";
import { rememberStarted, startedFrom } from "../agents/started-items";
import { isBusy, isEnded } from "../agents/status";
import { secretLooking } from "../agents/worktrees";
import { type TaskBoards, taskBoards } from "../board/boards.svelte";
import { type WorkerChanges, whoChanges } from "../board/describe";
import { type SessionBrowsers, sessionBrowsers } from "../browser/browser.svelte";
import { type BrowserPicks, browserPicks } from "../browser/picks.svelte";
import { Drafts } from "../coordinator/thread.svelte";
import type {
  AccountState,
  AgentKind,
  AgentModel,
  ProjectId,
  SessionId,
  SessionInfo,
  SetupProgress,
} from "../lib/protocol";
import { MAX_QUEUED, type QueuedMessage } from "../lib/protocol/agents";
import { CoreError, type Transport } from "../lib/transport";
import { commandOf, taskCommands } from "./commands.svelte";

/** What went wrong, in the core's words when the core said it. */
export function errorText(err: unknown): string {
  if (err instanceof CoreError) return err.error.message;
  return err instanceof Error ? err.message : String(err);
}

type OpenTaskDeps = {
  transport: Transport;
  sessions: AgentSessions;
  boards: TaskBoards;
  /** The sites the agent browsers wait to open. */
  browsers: SessionBrowsers;
  picks: BrowserPicks;
  asides: Asides;
  drafts: ContextDrafts;
  names: Providers;
  accounts: Accounts;
  /** The session that is open, or null while none is. */
  session: () => SessionInfo | null;
  /** Puts focus in the reply box once it shows what the model put there. */
  focusReply: () => Promise<void>;
  /** Opens a project file the task wrote, to edit. */
  openFile: (path: string) => void;
  /** Each task's unsent reply, shared by every open task; none: kept in memory only. */
  replies?: SvelteMap<SessionId, string>;
};

/** Task reply drafts kept in the browser's storage, one store for the whole window. */
let kept: Drafts | null = null;
function taskReplies(): Drafts {
  kept ??= new Drafts(undefined, "ovra.task.drafts");
  return kept;
}

/** Tests: the window's reply drafts forgotten, as with cleared storage, so one file's typing never reaches another's box. */
export function resetTaskReplies(): void {
  kept = null;
}

/** Puts `words` in `session`'s reply box, unless the person already wrote something there. */
export function draftReply(session: SessionId, words: string): void {
  const replies = taskReplies();
  if (words && !(replies.get(session) ?? "").trim()) replies.set(session, words);
}

/**
 * A part's copy while it is prepared (docs/specs/worktree-setup.md): the
 * setup's progress and the copied files that look like secrets; null when
 * the part is not being prepared or there is nothing to say.
 */
export function partSetup(
  sessions: AgentSessions,
  session: SessionInfo,
): { progress: SetupProgress | null; secrets: string[] } | null {
  const role = sessions.roles.get(session.id);
  if (role?.kind !== "worker" || session.status.state !== "preparing") return null;
  const secrets = secretLooking(role.included);
  return role.setup || secrets.length > 0 ? { progress: role.setup, secrets } : null;
}

/** Who starts the items handed out from an answer: the new-task form's picks. */
type ItemStarter = { agent: AgentKind; account: string | null; model: AgentModel | null };

export class OpenTask {
  /** Each task's unsent reply: a draft stays with its task when the person opens another, and over a reload. */
  readonly #replies: SvelteMap<SessionId, string>;
  /** What the person writes to the open task's agent. */
  get reply(): string {
    const id = this.current?.id;
    return id ? (this.#replies.get(id) ?? "") : "";
  }
  set reply(text: string) {
    const id = this.current?.id;
    if (id) this.#replies.set(id, text);
  }
  /** Each task's passage the next reply answers (`agents/quote.ts`). */
  readonly #quotes = new SvelteMap<SessionId, string>();
  /** The passage in full, for a task whose agent may no longer have it (`outOfContext` in quote.ts). */
  readonly #fullers = new SvelteMap<SessionId, string>();
  /** The passage the open task's next reply answers, or null. */
  get quote(): string | null {
    const id = this.current?.id;
    return id ? (this.#quotes.get(id) ?? null) : null;
  }
  set quote(text: string | null) {
    const id = this.current?.id;
    if (!id) return;
    this.#fullers.delete(id);
    if (text === null) this.#quotes.delete(id);
    else this.#quotes.set(id, clipQuote(text));
  }
  /**
   * The next reply answers `text`: it shows above the reply box, which takes the focus. `fuller`: the
   * passage in full, as the agent may no longer have it (`withQuote`); the box still shows one line.
   */
  replyTo(text: string, fuller: string | null = null): Promise<void> {
    this.quote = text;
    const id = this.current?.id;
    if (id && fuller) this.#fullers.set(id, fuller);
    return this.#d.focusReply();
  }
  /** `body` as the agent gets it: after the quoted passage, unless it is one of Claude's `/` commands. */
  #quoted(body: string): string {
    const id = this.current?.id;
    return body.startsWith("/") ? body : withQuote(this.quote, body, id ? (this.#fullers.get(id) ?? null) : null);
  }
  /** The reply went with its quote: neither waits above the box any more. */
  #unquote(id: SessionId): void {
    this.#quotes.delete(id);
    this.#fullers.delete(id);
  }
  /** An action runs: the controls that start another wait. */
  busy = $state(false);
  /** Why the last action failed. */
  error = $state<string | null>(null);

  readonly #d: OpenTaskDeps;

  constructor(deps: OpenTaskDeps) {
    this.#d = deps;
    this.#replies = deps.replies ?? new SvelteMap();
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
  /**
   * The session ended but can go on: a reply resumes it. A task's lead stops
   * when Ovra closes while its parts' reviews still wait, and the composer
   * under "N parts wait for review" must still send.
   */
  readonly canResume = $derived.by(() => {
    const current = this.current;
    return current !== null && isEnded(current.status) && current.resumable;
  });
  /** `/btw` is offered: the agent works and can answer from a branch of its conversation. */
  readonly canAside = $derived.by(() => {
    const current = this.current;
    return this.busyAgent && current !== null && this.#d.names.info(current.agent)?.capabilities.fork === true;
  });
  /** The reply is a side question (`/btw …`), answered without stopping the agent. */
  readonly sideQuestion = $derived(this.canAside && asideQuestion(this.reply) !== null);
  /** `!` makes a command in every task: the command is the person's own, as in their terminal, whatever the agent may do. */
  readonly canCommand = $derived(!!this.current);
  /** The reply is a command (`!` first) for the task's folder (docs/specs/person-commands.md). */
  readonly command = $derived(this.canCommand ? commandOf(this.reply) : null);
  /** A command of the open task runs: the next one waits for it. */
  readonly commandRuns = $derived.by(() => {
    const id = this.current?.id;
    return id ? taskCommands(this.#d.transport).running({ session: id }) : false;
  });
  /** As many replies wait as the core holds. */
  readonly queueFull = $derived((this.current?.queue?.length ?? 0) >= MAX_QUEUED);

  /** The reply box's button: what it says, what it does, and whether it can now. */
  readonly sendLabel = $derived(
    this.command !== null ? "Run" : this.sideQuestion ? "Ask now" : this.canQueue ? "Send after this step" : "Send",
  );
  readonly sendTitle = $derived.by(() => {
    const current = this.current;
    if (!current) return undefined;
    const name = this.#d.names.name(current.agent);
    if (this.command !== null)
      return this.commandRuns ? "Another command runs: stop it or wait for it" : "Runs in this task's folder";
    if (this.sideQuestion) return `${name} answers without stopping`;
    if (this.canResume)
      return this.#d.drafts.items(current.id).length > 0
        ? "Remove the added context first: a message that resumes the task goes without it"
        : `Starts ${name} again with this message`;
    return this.canQueue ? `Waits until ${name} finishes this step, then sends` : undefined;
  });
  readonly canSend = $derived.by(() => {
    const id = this.current?.id;
    if (!id) return false;
    if (this.sideQuestion) return !!asideQuestion(this.reply) && !this.#d.asides.answering(id);
    if (this.command !== null) return !this.busy && this.command !== "" && !this.commandRuns;
    return (
      !this.busy &&
      (this.canReply ||
        (this.canQueue && !this.queueFull) ||
        (this.canResume && this.#d.drafts.items(id).length === 0)) &&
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
    const current = this.current;
    const id = current?.id;
    const body = id ? quotes.expand(id, trimText(this.reply)) : "";
    if (!current || !id || !body) return Promise.resolve();
    if (this.sideQuestion) {
      const question = asideQuestion(body) ?? "";
      // One at a time; @-context does not go with it.
      if (!question || this.#d.asides.answering(id)) return Promise.resolve();
      // Answered beside the turn, which goes on; the session never sees it.
      this.reply = "";
      void this.#d.asides.ask(id, question);
      return Promise.resolve();
    }
    const command = this.command;
    if (command !== null) {
      if (!command) return Promise.resolve();
      // Its output goes with the next message; @-context stays for that message.
      return this.run(async () => {
        await taskCommands(this.#d.transport).run({ session: id }, command);
        this.#replies.delete(id);
      });
    }
    const { drafts, picks, sessions } = this.#d;
    if (drafts.unconfirmed(id).length > 0) {
      this.error = "Choose Send anyway or remove the marked item first.";
      return Promise.resolve();
    }
    const queue = this.canQueue;
    if (this.canResume) {
      // Resuming carries the message only: added context waits for the next one.
      if (drafts.items(id).length > 0) {
        this.error = "Remove the added context first: a message that resumes the task goes without it.";
        return Promise.resolve();
      }
      return this.resume();
    }
    return this.run(async () => {
      const text = this.#quoted(body);
      // What the person has open, when they share it and it changed since the last message.
      const open = await viewItems(this.#d.transport, current.project, id, id);
      const items = [...drafts.items(id), ...open.items];
      if (queue) {
        // It waits for the turn to end; picks go with the next message sent.
        await sessions.queue(id, text, items);
      } else {
        // The session's next message carries the picks.
        await picks.attach(id);
        await sessions.send(id, text, items);
      }
      open.sent();
      this.#replies.delete(id);
      if (text !== body) this.#unquote(id);
      drafts.clear(id);
      taskCommands(this.#d.transport).sent({ session: id });
    });
  }

  /** `text` in the reply box after the draft, and the focus there: what the person then asks is about it. */
  askAbout(text: string): Promise<void> {
    const draft = this.reply.trimEnd();
    this.reply = draft ? `${draft}\n\n${text}` : text;
    return this.#d.focusReply();
  }

  /** A queued message back in the reply box, out of the queue. */
  editQueued(message: QueuedMessage): Promise<void> {
    const id = this.current?.id;
    if (!id) return Promise.resolve();
    return this.run(async () => {
      await this.#d.sessions.unqueue(id, message.id);
      // Its quote goes back above the box, unless another waits there.
      const { quote, full, rest } = splitQuote(message.text);
      if (quote !== null && full !== null && !this.#quotes.has(id)) {
        this.#quotes.set(id, quote);
        if (full !== quote) this.#fullers.set(id, full);
      }
      const back = quote !== null && this.#quotes.get(id) === quote ? rest : message.text;
      const draft = this.#replies.get(id)?.trim() ? (this.#replies.get(id) ?? "").trimEnd() : "";
      this.#replies.set(id, draft ? `${draft}\n\n${back}` : back);
      await this.#d.focusReply();
    });
  }

  /** A queued message out of the queue, unsent. */
  removeQueued(message: QueuedMessage): Promise<void> {
    const id = this.current?.id;
    if (!id) return Promise.resolve();
    return this.run(() => this.#d.sessions.unqueue(id, message.id));
  }

  /** When Ovra continues the open session by itself: its plan hit its usage limit. */
  readonly planWait = $derived(this.current?.plan_wait_ms ?? null);
  /** That wait tries a turn that failed in passing again, not the plan's limit. */
  readonly waitRetry = $derived(this.current?.wait_retry === true);

  /** Ovra does not continue the open session by itself when the limit resets. */
  cancelPlanWait(): Promise<void> {
    const id = this.current?.id;
    if (!id) return Promise.resolve();
    return this.run(() => this.#d.sessions.cancelPlanWait(id));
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
    const body = id ? quotes.expand(id, trimText(this.reply)) : "";
    if (!id || !body) return Promise.resolve();
    return this.run(async () => {
      const text = this.#quoted(body);
      await this.#d.sessions.resume(id, text);
      this.#replies.delete(id);
      if (text !== body) this.#unquote(id);
      taskCommands(this.#d.transport).sent({ session: id });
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

  /** The last turn ended in an error other than a signed-out account: Retry can ask again. */
  readonly turnFailed = $derived(turnError(this.messages) !== null && this.signedOut === null);
  /** The open session planned first and waits for its plan to be approved. */
  readonly planReady = $derived(this.current?.planning === true);
  /** A part's copy could not be prepared: the open part's own, or any of the open task's. */
  readonly setupFailed = $derived.by(() => {
    const current = this.current;
    if (!current) return false;
    const { sessions } = this.#d;
    const ids = sessions.roles.get(current.id)?.kind === "coordinator" ? sessions.workers(current.id) : [current.id];
    return ids.some((id) => {
      const role = sessions.roles.get(id);
      return role?.kind === "worker" && (role.setup?.failed ?? null) !== null;
    });
  });

  /** What the person last asked, to ask again after a turn that ended in an error. */
  readonly lastAsk = $derived.by(() => {
    const found = [...(this.messages ?? [])].reverse().find((m) => m.kind === "user_text" && m.from === "person");
    return found?.kind === "user_text" ? found.text : null;
  });

  /** Retry on the error that ended the turn: the last request again, as a reply or by resuming. */
  readonly retryTurn = $derived(this.signedOut ? undefined : this.askAgain);

  /** The last request again, as a reply or by resuming: also once a signed-out account is signed in. */
  get askAgain(): (() => void) | undefined {
    const id = this.current?.id;
    const body = this.lastAsk;
    if (!id || !body || this.busy) return undefined;
    const { sessions } = this.#d;
    if (this.canReply) return () => void this.run(() => sessions.send(id, body));
    if (this.current?.resumable) return () => void this.run(() => sessions.resume(id, body));
    return undefined;
  }

  /**
   * Going back to an earlier turn (`docs/specs/rewind.md`): in a session the person talks to (in their folder, one
   * agent in its own copy, research), never a task's lead or its parts, and while a box takes the message back.
   */
  readonly goesBack = $derived.by(() => {
    const current = this.current;
    if (current === null || (isEnded(current.status) && !current.resumable)) return false;
    const role = this.#d.sessions.roles.get(current.id);
    if (current.mode === "isolated") return role?.kind === "worker" && role.coordinator === null;
    return role === undefined;
  });
  /** The open session's turns that can be gone back to, as last asked. */
  #checkpoints = $state<{ session: SessionId; turns: Set<number> } | null>(null);
  readonly checkpoints = $derived(
    this.#checkpoints && this.#checkpoints.session === this.current?.id ? this.#checkpoints.turns : undefined,
  );

  /**
   * Asks for the turns again: the panel's effect calls it whenever a turn ends (a new checkpoint, or an old one
   * dropped). Returns the effect's cleanup: an answer that comes after the panel closed or asked again is dropped
   * unread, as reading `current` then reads the closed panel's state.
   */
  watchCheckpoints(): (() => void) | undefined {
    const current = this.current;
    const id = this.goesBack ? current?.id : undefined;
    if (!id || !current || isBusy(current.status)) return;
    void this.messages?.length;
    let wanted = true;
    void this.#d.sessions.checkpoints(id).then((turns) => {
      if (wanted && this.current?.id === id) this.#checkpoints = { session: id, turns };
    });
    return () => {
      wanted = false;
    };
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

  /**
   * Sets the files and the conversation back to before `turn`, stopping a running turn first; its message `text`
   * comes back to the box unless a draft is there.
   */
  goBack(turn: number, text: string): Promise<void> {
    const id = this.current?.id;
    if (!id) return Promise.resolve();
    return this.run(async () => {
      await this.#stopTurn(id);
      const { restored, conflicts } = await this.#d.sessions.goBack(id, turn);
      this.#wentBack = { session: id, text: resultText(restored, conflicts, false), at: this.messages?.length ?? 0 };
      if (!this.reply.trim()) this.reply = text;
      await this.#d.focusReply();
    });
  }

  /**
   * Goes back to before `turn` and sends `text` from there at once: an edit of an earlier message that rewinds
   * (`docs/specs/rewind.md`).
   */
  sendFrom(turn: number, text: string): Promise<void> {
    const id = this.current?.id;
    if (!id) return Promise.resolve();
    return this.run(async () => {
      await this.#stopTurn(id);
      await this.#d.sessions.goBack(id, turn);
      const info = this.#d.sessions.byId.get(id);
      if (info && isEnded(info.status)) await this.#d.sessions.resume(id, text);
      else await this.#d.sessions.send(id, text);
    });
  }

  /** Ends `id`'s running turn, if one runs, and waits until it has ended. */
  async #stopTurn(id: SessionId): Promise<void> {
    const { sessions } = this.#d;
    if (!isBusy(sessions.byId.get(id)?.status ?? null)) return;
    await sessions.interrupt(id);
    await new Promise<void>((done) => {
      const stop = $effect.root(() => {
        $effect(() => {
          if (isBusy(sessions.byId.get(id)?.status ?? null)) return;
          done();
          queueMicrotask(stop);
        });
      });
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

  /** A Split-into-parts worker's name for the person: its title, else its id. */
  workerName(id: SessionId): string | undefined {
    return this.#d.sessions.partTitle(id);
  }

  /** A part of the open task by the id Ovra's notes name it with, for the person: its title, if it has one. */
  partTitle(name: string): string | undefined {
    const { sessions } = this.#d;
    if (!this.current) return undefined;
    const part = sessions.workers(this.current.id).find((id) => {
      const role = sessions.roles.get(id);
      return role?.kind === "worker" && role.name === name;
    });
    return part ? sessions.partTitle(part) : undefined;
  }

  /** The open task's board, if the open session leads a task: its coordinator, or a solo task's one agent. */
  readonly board = $derived.by(() => {
    const role = this.current ? this.#d.sessions.roles.get(this.current.id) : undefined;
    if (role?.kind === "worker") return role.coordinator === null ? role.task : null;
    return role?.kind === "coordinator" ? role.task : null;
  });
  /**
   * What the open lead asked on cards with buttons: its open settings requests
   * and questions with options or an action, the ones the person answered on a
   * card (a Needs you item about one is that card again, answered), the sites
   * of the ones answered, and the sites its browser waits to open. Its
   * answers' Needs you leaves these out. An open plain question is not one:
   * the core puts the lead's own Needs you on the board as one.
   */
  readonly asks = $derived.by((): string[] => {
    const id = this.current?.id;
    if (!id) return [];
    const sites = this.#d.browsers.asks.filter((a) => a.session === id).map((a) => a.origin);
    const { boards } = this.#d;
    const entries = this.board ? (boards.entries.get(this.board) ?? []) : [];
    const open = new Set(this.board ? boards.openForPerson(this.board).map((e) => e.id) : []);
    /** Questions the person answered on a card (never Ovra, which only says they answered in the conversation). */
    const onCard = new Set(
      entries.flatMap((e) => (e.body.kind === "answer" && e.author.kind === "person" ? [e.body.question] : [])),
    );
    const carded = entries.flatMap((e) => {
      if (e.author.kind !== "coordinator" || e.body.kind !== "question") return [];
      const { text, title, options, done, settings } = e.body;
      const hosts = (settings ?? []).flatMap((c) => (c.key === "site" ? [c.site.host] : []));
      const buttons = !!settings?.length || !!options?.length || !!done;
      // A card answered stays answered: its answer shows once, as the answered card in the conversation, and
      // the Needs you item it came from never asks it again (owner, 2026-12-08).
      if (!buttons && (open.has(e.id) || !onCard.has(e.id))) return hosts;
      return [[title ?? "", text, ...hosts].join(" ")];
    });
    return [...carded, ...sites];
  });
  /** A question on the open task's board in its words, by its id; null when the board does not hold it. */
  askedWords(id: string): string | null {
    const entry = this.board ? this.#d.boards.entries.get(this.board)?.find((e) => e.id === id) : undefined;
    return entry?.body.kind === "question" ? entry.body.text : null;
  }
  /** When a question on the task's board was asked (ms); null when not known. */
  askedAt(id: string): number | null {
    const entry = this.board ? this.#d.boards.entries.get(this.board)?.find((e) => e.id === id) : undefined;
    return entry?.body.kind === "question" ? (entry.at_ms ?? null) : null;
  }
  /** What each part of the open task changed, for the board's "Who changes what". */
  readonly partChanges = $derived.by((): WorkerChanges[] => {
    const { sessions } = this.#d;
    if (!this.current || !this.board) return [];
    return sessions.workers(this.current.id).map((id) => {
      const role = sessions.roles.get(id);
      return {
        // The board names parts by their ids.
        worker: role?.kind === "worker" ? role.name : id,
        paths: sessions.changes(id).flatMap((f) => (f.from ? [f.path, f.from] : [f.path])),
        // As the core: an ended worker's claims, or a discarded one's, no longer count.
        active:
          !isEnded(sessions.byId.get(id)?.status ?? { state: "idle" }) &&
          sessions.reviews.get(id)?.state !== "rejected",
      };
    });
  });
  /** Files two parts of the open task claim or change: the Board tab says so. */
  readonly overlaps = $derived.by(() => {
    if (!this.board) return 0;
    return whoChanges(this.#d.boards.entries.get(this.board) ?? [], this.partChanges).filter((r) => r.overlap).length;
  });
  /** A task's parts, or a part itself, whose changes wait in Reviews. */
  readonly waiting = $derived.by(() => {
    const current = this.current;
    const kind = current ? this.#d.sessions.roles.get(current.id)?.kind : undefined;
    if (!current || !kind) return 0;
    if (kind === "coordinator") return this.#d.sessions.waitingInTask(current.id);
    return this.#d.sessions.waitsForReview(current.id) ? 1 : 0;
  });

  /** An idle session's last answer: a research report, or numbered items to hand out. */
  readonly lastAnswer = $derived(this.current && !isBusy(this.current.status) ? reportOf(this.messages) : null);
  /** An idle research session's answer, for Save as doc and Turn into task. */
  readonly report = $derived(this.current?.mode === "research" ? this.lastAnswer : null);
  /** The question the report answers: the person's first message. */
  readonly question = $derived.by(() => {
    const first = this.messages?.find((m) => m.kind === "user_text" && m.from === "person");
    return first?.kind === "user_text" ? first.text : (this.current?.title ?? "Research");
  });
  /** Where the open session's report was saved, while that report is the one shown. */
  #savedReport = $state<{ session: SessionId; report: string; path: string } | null>(null);
  readonly saved = $derived.by(() => {
    const saved = this.#savedReport;
    return saved && saved.session === this.current?.id && saved.report === this.report ? saved.path : null;
  });

  /** Save as doc: a new file under docs/research/, written by the person's press, then opened. */
  saveReport(): Promise<void> {
    const current = this.current;
    const text = this.report;
    if (!current || !text) return Promise.resolve();
    const { transport, openFile } = this.#d;
    const question = this.question;
    return this.run(async () => {
      const now = new Date();
      for (let n = 1; n <= 20; n++) {
        const path = reportPath(question, now, n);
        try {
          await transport.call({ method: "fs.create", params: { project: current.project, path } });
        } catch (err) {
          if (err instanceof CoreError && err.error.code === "conflict") continue;
          throw err;
        }
        await transport.call({
          method: "fs.write_file",
          params: { project: current.project, path, text: reportFile(question, text), expected_mtime_ms: null },
        });
        this.#savedReport = { session: current.id, report: text, path };
        openFile(path);
        return;
      }
      throw new Error(`every name for this report in ${REPORT_DIR} is taken`);
    });
  }

  /** The Ready to start items of an idle session's last report, which the person can hand to agents of their own. */
  readonly items = $derived.by(() => {
    const answer = this.lastAnswer;
    if (!answer) return [];
    // Only a report's Ready to start hands out work: any other numbered list
    // is a description (what changed, in what order), not tasks to start.
    return readyItems(answer);
  });

  /** The reply that answers the last answer's Needs you, or null when it asks nothing. */
  readonly #scaffold = $derived(this.lastAnswer ? answerScaffold(this.lastAnswer) : null);
  readonly canAnswer = $derived(this.#scaffold !== null);

  /**
   * The answers written on an answer's Needs you cards, as the
   * person's message: now, after this step, or resuming the task. The draft
   * in the reply box stays where it is.
   */
  sendAnswers(text: string): Promise<void> {
    const current = this.current;
    if (!current || !text.trim()) return Promise.resolve();
    const { sessions } = this.#d;
    const queue = this.canQueue;
    const resume = this.canResume;
    return this.run(async () => {
      if (resume) await sessions.resume(current.id, text);
      else if (queue) await sessions.queue(current.id, text, []);
      else await sessions.send(current.id, text, []);
      taskCommands(this.#d.transport).sent({ session: current.id });
    });
  }

  /**
   * Answer in reply: one question is what the reply answers, shown above the box with its x, as Reply
   * does (owner, 2026-12-08); several go in the box as quotes, after any draft. The box takes focus.
   */
  answerInReply(): Promise<void> {
    const one = this.lastAnswer ? needsQuestions(this.lastAnswer) : null;
    if (one?.length === 1 && one[0]) return this.replyTo(one[0]);
    const scaffold = this.#scaffold;
    if (!scaffold) return Promise.resolve();
    const draft = this.reply.trimEnd();
    if (!draft.includes(scaffold.trim())) this.reply = draft ? `${draft}\n\n${scaffold}` : scaffold;
    return this.#d.focusReply();
  }
  /** What became of the open session's answer's items (kept across reloads), re-read after each start or Undo. */
  #startedTick = $state(0);
  readonly #started = $derived.by(() => {
    void this.#startedTick;
    const id = this.current?.id;
    const from = this.lastAnswer;
    return id && from ? startedFrom(id, from) : null;
  });
  /** The numbers started from the open session's answer; null while none are (or Undo took them back). */
  readonly itemsStarted = $derived(this.#started && !this.#started.undone ? this.#started.ns : null);
  /** They started by themselves, as the answer's Ready to start. */
  readonly itemsAuto = $derived(this.#started?.auto === true && !this.#started.undone);
  /** The sessions started from the shown answer in this sitting, which Undo stops. */
  #startedIds = $state<{ answer: string; ids: SessionId[] } | null>(null);
  readonly canUndoItems = $derived(
    this.itemsStarted !== null && this.#startedIds !== null && this.#startedIds.answer === this.lastAnswer,
  );

  /**
   * Do 1, 3 and 5: each picked item starts its own agent in its own copy, with
   * the agent and account the task form has picked. Beyond the agent limit
   * the core queues them; the open session stays open.
   */
  startItems(ns: number[], by: ItemStarter, auto = false): Promise<void> {
    const current = this.current;
    const from = this.lastAnswer;
    const asked = this.question;
    const picked = this.items.filter((item) => ns.includes(item.n));
    if (!current || !from || picked.length === 0) return Promise.resolve();
    const { accounts, sessions } = this.#d;
    const at = current.project;
    return this.run(async () => {
      const use = by.agent === "claude" ? by.account : null;
      if (use && !accounts.isProjects(at, use)) await accounts.setProject(at, use);
      const done: number[] = [];
      const ids: SessionId[] = [];
      try {
        for (const item of picked) {
          ids.push(await sessions.startSolo(at, itemPrompt(asked, item, picked.length - 1), by.agent, [], by.model));
          done.push(item.n);
        }
      } finally {
        if (done.length > 0) {
          rememberStarted(current.id, from, { ns: done, auto, undone: false });
          this.#startedIds = { answer: from, ids };
          this.#startedTick++;
        }
      }
    });
  }

  /** The answers whose Ready to start items were tried by themselves in this sitting. */
  readonly #autoTried = new Set<string>();
  /**
   * The person already agreed to what a report lists under Ready to start
   * (agents/roles/answers.md): a fresh report's items start by themselves,
   * once, with Undo. An old report, one already started or taken back, or a
   * session that did not just go idle starts nothing.
   */
  autoStartReady(by: ItemStarter, now = Date.now()): Promise<void> {
    const current = this.current;
    const from = this.lastAnswer;
    if (!current || !from || this.#started || this.busy || current.status.state !== "idle") return Promise.resolve();
    if (now - (current.status_since_ms ?? 0) > FRESH_REPORT_MS) return Promise.resolve();
    const ready = readyItems(from);
    // One try per answer: a start that failed says so and leaves the card.
    const key = `${current.id}\n${from}`;
    if (ready.length === 0 || this.#autoTried.has(key)) return Promise.resolve();
    this.#autoTried.add(key);
    return this.startItems(
      ready.map((i) => i.n),
      by,
      true,
    );
  }

  /** Undo: the items started from the shown answer stop and leave the list; the card offers them again. */
  undoItems(): Promise<void> {
    const current = this.current;
    const from = this.lastAnswer;
    const started = this.#startedIds;
    if (!current || !from || !started || started.answer !== from) return Promise.resolve();
    const { sessions } = this.#d;
    return this.run(async () => {
      for (const id of started.ids) await sessions.cancel(id);
      rememberStarted(current.id, from, { ns: [], auto: false, undone: true });
      this.#startedIds = null;
      this.#startedTick++;
    });
  }
}

/** A report this recent (since its session went idle) still starts its Ready to start items by itself. */
export const FRESH_REPORT_MS = 30 * 60_000;

/** The model of an open task over `transport`'s shared stores, as a sheet makes it. */
export function openTask(
  transport: Transport,
  ui: Pick<OpenTaskDeps, "session" | "focusReply" | "openFile">,
): OpenTask {
  return new OpenTask({
    transport,
    sessions: agentSessions(transport),
    boards: taskBoards(transport),
    browsers: sessionBrowsers(transport),
    picks: browserPicks(transport),
    asides: asides(transport),
    drafts: contextDrafts(transport),
    names: providers(transport),
    accounts: claudeAccounts(transport),
    replies: taskReplies(),
    ...ui,
  });
}
