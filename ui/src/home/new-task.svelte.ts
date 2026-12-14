// The Coordinator field's state (docs/specs/redesign-board.md, H4): what the
// person typed, how the task runs, why it cannot start yet, and the task it
// started last. `Composer.svelte` draws it. After Start the field is empty
// and keeps the focus; the new card appears at the end of Working.

import type { ContextDrafts } from "../agents/context.svelte";
import { trimText } from "../agents/inline";
import type { AgentPrefs } from "../agents/prefs.svelte";
import { clipQuote, withQuote } from "../agents/quote";
import { quotes } from "../agents/quotes.svelte";
import { viewItems } from "../agents/sees.svelte";
import type { AgentSessions } from "../agents/sessions.svelte";
import type { Accounts } from "../agents/setup/claude-accounts.svelte";
import { leadingCommand } from "../agents/slash";
import { isEnded } from "../agents/status";
import { attemptAgents } from "../agents/task-mode";
import { MODELS } from "../levels/rule";
import type { AgentEffort, AgentKind, AgentModel, Level, ProjectId, SessionId } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import type { HandOff } from "./hand-off.svelte";

/**
 * How a task runs: through the Coordinator (the default), as one agent in
 * its own copy, in the person's folder, or reading only.
 */
export type How = "coordinator" | "solo" | "folder" | "research";

/**
 * Why Start cannot work now, and the one thing that helps: a Settings page,
 * the task in the way, or signing the account in; `instead` is a quieter
 * second way on, another signed-in account to switch to.
 */
export type Blocker = {
  text: string;
  action:
    | { label: string; settings: "agents" | "extras" }
    | { label: string; open: SessionId }
    /** Signs the account in with one press (agents/setup/sign-in.svelte.ts). */
    | { label: string; signIn: string }
    | null;
  instead?: { label: string; account: string };
};

export type Started = { id: SessionId; title: string };

export class Composer {
  text = $state("");
  /** The passage of the Coordinator's conversation the next message answers (`agents/quote.ts`). */
  #quote = $state<string | null>(null);
  get quote(): string | null {
    return this.#quote;
  }
  set quote(text: string | null) {
    this.#quote = text === null ? null : clipQuote(text);
    this.#fuller = null;
  }
  /** The passage in full, when the Coordinator may no longer have it (`outOfContext` in quote.ts). */
  #fuller: string | null = null;
  /** The next message answers `text`; `fuller`: the passage in full, as the Coordinator may no longer have it. */
  replyTo(text: string, fuller: string | null = null): void {
    this.quote = text;
    this.#fuller = fuller;
  }
  /** Open upward from the field, with its options. */
  open = $state(false);
  busy = $state(false);
  error = $state<string | null>(null);
  how = $state<How>("coordinator");
  agent = $state<AgentKind>("claude");
  /** Claude only: the account to start with; null for the project's. */
  account = $state<string | null>(null);
  /** Claude only, from the run settings: null for the account's own (or Settings' rule). */
  model = $state<AgentModel | null>(null);
  effort = $state<AgentEffort | null>(null);
  /** The model came from `/model` in the box: it is for this task only. */
  modelTyped = $state(false);
  /** Claude commands the box's `/` menu offers now: a text that starts with one runs as one agent. */
  commands = $state<string[]>([]);
  /** The text Start took out of the box, while it starts: how it runs still reads it. */
  #starting: string | null = null;
  /** A plan first, for one agent in a copy or in the folder. */
  plan = $state(false);
  /** How many agents try it, each in its own copy (Settings > Extras). */
  tries = $state(1);
  /** Other projects it changes too, each in its own copy (Settings > Extras). */
  repos = $state<ProjectId[]>([]);
  /**
   * Started from the Coordinator page or its box: the message and how
   * starting went join the project's Coordinator conversation (`coordinator.*`).
   */
  fromCoordinator = false;
  /** The task Start began last, until the person dismisses its line. */
  started = $state<Started | null>(null);

  constructor(
    private readonly sessions: AgentSessions,
    private readonly accounts: Accounts,
    private readonly drafts: ContextDrafts,
    private readonly project: () => ProjectId | null,
    /** The opt-ins of Settings > Extras, and the other agents that can start now. */
    private readonly extras: {
      prefs: Pick<AgentPrefs, "planFirst" | "attempts" | "multiRepo">;
      startable: () => AgentKind[];
    },
  ) {}

  /** Takes what another place handed over: its text, chips and how it runs, nothing else carried from before. */
  take(what: HandOff): void {
    this.text = what.text;
    this.how = what.how;
    this.agent = what.agent ?? "claude";
    this.account = what.account ?? null;
    this.model = what.model ?? null;
    this.effort = what.effort ?? null;
    this.modelTyped = false;
    this.plan = false;
    this.tries = 1;
    this.repos = [];
    this.error = null;
    const project = this.project();
    if (!what.context || !project) return;
    this.drafts.clear(this.target);
    // A chip the core no longer takes (its file is gone) is left out; the text still says what it was.
    for (const item of what.context) void this.drafts.add(project, this.target, item).catch(() => {});
  }

  /** Plan first is on in Extras and fits how it runs. */
  get offersPlan(): boolean {
    return this.extras.prefs.planFirst && (this.runs === "solo" || this.runs === "folder");
  }

  /** Several attempts are on in Extras and it runs alone in a copy of one repository. */
  get offersAttempts(): boolean {
    return this.extras.prefs.attempts && this.runs === "solo" && this.repos.length === 0;
  }

  /** Claude only: the model and effort the person chose; null leaves them to the account and Settings' rule. */
  get level(): Level | null {
    if (this.agent !== "claude" || (this.model === null && this.effort === null)) return null;
    return { ...(this.model ? { model: this.model } : {}), ...(this.effort ? { effort: this.effort } : {}) };
  }

  /** `/model` in the box: this task starts with `model` (null for the account's default). */
  chooseModel(model: AgentModel | null): void {
    this.model = model;
    this.modelTyped = true;
  }

  /** Several repositories are on in Extras: Claude alone in a copy can change other projects too. */
  get offersRepos(): boolean {
    return this.extras.prefs.multiRepo && this.agent === "claude" && this.how !== "folder" && this.how !== "research";
  }

  /** The `@` context's target: the project's new-task box. */
  get target(): `new:${string}` {
    return `new:${this.project() ?? ""}`;
  }

  /** How it really runs: only Claude coordinates, so another agent works alone in a copy (D9). */
  get runs(): How {
    // The core links other repositories to one agent in its own copy only (ADR 0018). A Claude command runs
    // in the session it starts: the Coordinator would only read its words.
    if (this.how === "coordinator" && (this.agent !== "claude" || this.repos.length > 0 || this.runsCommand))
      return "solo";
    return this.how;
  }

  /** The text starts with a Claude command; `/model` is Ovra's own here and runs nothing. */
  private get runsCommand(): boolean {
    const command = leadingCommand(this.#starting ?? this.text, this.commands);
    return command !== null && command !== "model";
  }

  /** Why Start cannot work now; null when it can. */
  get blocker(): Blocker | null {
    return this.accountBlocker ?? this.placeBlocker;
  }

  private get accountBlocker(): Blocker | null {
    if (this.agent !== "claude" || this.accounts.overview === null) return null;
    const account = this.account ?? this.accounts.projectAccount;
    const state = this.accounts.state(account)?.setup.state.state;
    const settings = { label: "Open Settings", settings: "agents" as const };
    const offer = this.accounts.signedOutOffer(account);
    if (offer) {
      // The account chosen for this task signs back in; another signed-in account is only the second way on.
      const name = this.accounts.list.length > 1 ? this.accounts.name(account) : "Claude";
      const blocker: Blocker = { text: `${name} is signed out.`, action: { label: "Sign in", signIn: offer.signIn } };
      if (offer.instead)
        blocker.instead = { label: `Use ${offer.instead.account.name}`, account: offer.instead.account.id };
      return blocker;
    }
    if (state === "not_found") return { text: "Install Claude to give it tasks.", action: settings };
    if (state && state !== "ready")
      return { text: "Claude needs setting up before it can take tasks.", action: settings };
    return null;
  }

  /**
   * One task at a time works in the folder; research has places of its own (ADR 0005, 0013). A finished folder
   * task with nothing waiting gives the folder up: the core stops it when the next one starts.
   */
  private get placeBlocker(): Blocker | null {
    const project = this.project();
    if (!project) return null;
    if (this.runs === "folder") {
      const holder = this.sessions
        .inProject(project)
        .find(
          (s) =>
            s.mode === "direct" &&
            this.sessions.roles.get(s.id)?.kind !== "coordinator" &&
            !isEnded(s.status) &&
            (s.status.state !== "idle" || this.sessions.waitsForReview(s.id)),
        );
      if (holder)
        return {
          text:
            holder.status.state === "idle"
              ? `Keep or undo "${holder.title}" first: its changes wait in your folder.`
              : `"${holder.title}" works in your folder. One task at a time works there.`,
          action: { label: "Open it", open: holder.id },
        };
    }
    const capacity = this.sessions.capacity.get(project);
    if (this.runs === "research" && capacity && capacity.research_working >= capacity.research_limit)
      return capacity.research_limit === 0
        ? { text: "Research is off in Settings.", action: { label: "Open Settings", settings: "extras" } }
        : { text: `All ${capacity.research_limit} research agents are busy.`, action: null };
    return null;
  }

  /**
   * Takes a leading `/model <name>` out of the text and picks that model; false when the name is not a model
   * (the error says so) or nothing else is left to start.
   */
  private typedModel(): boolean {
    const found = /^\s*\/model(?=\s|$)(?:[^\S\n]+(\S+))?[^\S\n]*(?:\n|$)?([\s\S]*)$/.exec(this.text);
    if (!found) return true;
    const name = found[1] ?? "";
    const model = MODELS.find((m) => m === name);
    if (model === undefined && name !== "default") {
      this.error = name
        ? `"${name}" is not a model: use ${MODELS.join(", ")} or default.`
        : "Choose a model after /model.";
      return false;
    }
    this.chooseModel(model ?? null);
    this.text = (found[2] ?? "").trim();
    return this.text !== "";
  }

  /** Starts new tasks with `id` from now on: this task, and every project's default. */
  async useAccount(id: string): Promise<void> {
    this.account = id;
    this.error = null;
    try {
      await this.accounts.makeDefault(id, this.project());
    } catch (err) {
      this.error = `Could not make it the default: ${err instanceof CoreError ? err.error.message : String(err)}`;
    }
  }

  get canStart(): boolean {
    return !this.busy && this.blocker === null && this.text.trim() !== "" && this.project() !== null;
  }

  /**
   * Starts the task; resolves with its session, or null when it did not start (the error says why). From the
   * Coordinator's box the default way tells the Coordinator instead, which answers or starts a task itself
   * (docs/specs/coordinator-answers.md): that resolves with "" once sent. `task` starts a task in any case.
   */
  async start({ task = false }: { task?: boolean } = {}): Promise<SessionId | null> {
    const project = this.project();
    if (!project || !this.canStart) return null;
    // `/model opus` typed without the menu still only picks the model: Ovra starts Claude with it.
    if (this.agent === "claude" && !this.typedModel()) return null;
    const body = quotes.expand(this.target, trimText(this.text));
    if (body.trim() === "") return null;
    if (this.drafts.unconfirmed(this.target).length > 0) {
      this.error = "Choose Send anyway or remove the marked item first.";
      return null;
    }
    this.busy = true;
    this.error = null;
    const context = this.drafts.items(this.target);
    const level = this.level;
    // The text leaves the box at once: what the person types while the task starts is the next one.
    this.#starting = body;
    this.text = "";
    try {
      // The core starts a task through the Coordinator or in a copy with the project's account, so a
      // chosen one becomes the project's first, unless it is known to be already.
      if (this.agent === "claude" && this.account && !this.accounts.isProjects(project, this.account))
        await this.accounts.setProject(project, this.account);
      // What the person has open, when they share it (docs/specs/sees.md).
      const open = await viewItems(this.drafts.transport, project, this.target, null);
      const id = await this.begin(project, body, [...context, ...open.items], level, task);
      this.quote = null;
      this.started = id ? { id, title: body.split("\n")[0] ?? body } : null;
      // Working in the person's own folder (or reading only) is chosen for one task: the next goes to a copy again.
      if (this.how === "folder" || this.how === "research") this.how = "coordinator";
      // A model from `/model` is for one task; one chosen in the run settings stays.
      if (this.modelTyped) this.model = null;
      this.modelTyped = false;
      this.drafts.clear(this.target);
      this.repos = [];
      return id;
    } catch (err) {
      this.error = `Could not start: ${err instanceof CoreError ? err.error.message : String(err)}`;
      // Nothing is lost: the text that did not start comes back, above anything typed since.
      this.text = this.text.trim() ? `${body}\n${this.text}` : body;
      return null;
    } finally {
      this.#starting = null;
      this.busy = false;
    }
  }

  private begin(
    project: ProjectId,
    body: string,
    context: ReturnType<ContextDrafts["items"]>,
    level: Level | null,
    task: boolean,
  ): Promise<SessionId> {
    const plan = this.plan && this.offersPlan;
    switch (this.runs) {
      case "coordinator":
        if (this.fromCoordinator && !task)
          // A reply to a passage of its conversation: the quote goes first. A task started from the box
          // goes without it, so its name stays the person's own words.
          return this.sessions
            .tellCoordinator(
              project,
              body.startsWith("/") ? body : withQuote(this.quote, body, this.#fuller),
              context,
              this.agent,
              level,
              this.agent === "claude" ? this.account : null,
            )
            .then(() => "");
        return this.sessions.startTask(project, body, context, this.agent, level, this.fromCoordinator);
      case "solo":
        return this.sessions.startAttempts(
          project,
          body,
          this.offersAttempts ? attemptAgents(this.agent, this.extras.startable(), this.tries) : [this.agent],
          context,
          level,
          plan,
          this.offersRepos ? this.repos : [],
          this.fromCoordinator,
        );
      case "folder":
      case "research":
        return this.sessions
          .start(
            project,
            body,
            this.agent === "claude" ? this.account : null,
            this.runs === "folder" ? "direct" : "research",
            context,
            this.agent,
            level,
            plan,
          )
          .then((s) => s.id);
    }
  }
}
