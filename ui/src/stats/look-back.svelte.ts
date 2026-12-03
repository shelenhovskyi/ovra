// Look back with an agent (docs/specs/week-overview.md): the core's
// suggestions to always allow, and a read-only research session that turns
// the person's own words into AGENTS.md lines. Nothing changes until the
// person presses Add: a rule through `stats.allow`, a line as "Remember
// this" writes it.

import { agentSessions } from "../agents/sessions.svelte";
import { RULES_FILE, readText, rememberRule } from "../catalog/teach";
import type { AgentMessage, AllowSuggestion, CoreEvent, ProjectId, SessionId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { hasRule, lookBackPrompt, type ProposedRule, readRules } from "./look-back";

export type LookPhase = "idle" | "working" | "done";

function message(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

export class LookBack {
  phase = $state<LookPhase>("idle");
  /** Commands the person allowed by hand that a rule could allow from now on. */
  allow = $state<AllowSuggestion[]>([]);
  /** Lines the agent proposes for AGENTS.md. */
  rules = $state<ProposedRule[]>([]);
  /** Why the look back or one of its steps failed. */
  error = $state<string | null>(null);
  /** The suggestion being added, by its text. */
  adding = $state<string | null>(null);
  /** The research session while it works. */
  session = $state<SessionId | null>(null);

  /** Grows with each run and stop: an older run that wakes up after an await gives up. */
  private run_ = 0;
  /** Events heard while `agents.start` runs, before the session's id is known. */
  private early: CoreEvent[] | null = null;
  private answer = "";
  private readonly off: () => void;

  constructor(
    private readonly transport: Transport,
    private readonly project: ProjectId,
  ) {
    this.off = transport.onEvent((event) => this.apply(event));
  }

  dispose(): void {
    this.off();
    this.stop();
  }

  /** Reads the suggestions, then starts the agent when the person said something to look at. */
  async start(): Promise<void> {
    if (this.phase === "working") return;
    const run = ++this.run_;
    this.phase = "working";
    this.error = null;
    this.allow = [];
    this.rules = [];
    this.answer = "";
    let notes: Parameters<typeof lookBackPrompt>[0];
    try {
      const reply = await this.transport.call({ method: "stats.look_back", params: { project: this.project } });
      if (run !== this.run_) return;
      this.allow = reply.data.allow;
      notes = reply.data.notes;
    } catch (err) {
      if (run === this.run_) this.fail(`The last two weeks could not be read: ${message(err)}`);
      return;
    }
    const prompt = lookBackPrompt(notes);
    if (prompt === null) {
      this.phase = "done";
      return;
    }
    this.early = [];
    let session: SessionId;
    try {
      const reply = await this.transport.call({
        method: "agents.start",
        params: {
          project: this.project,
          agent: "claude",
          mode: "research",
          prompt,
          account: null,
          // The person's words go out to the model only; no web search sends them anywhere else.
          no_web: true,
        },
      });
      session = reply.data.id;
      // The page shows what it found: the session stays out of the task list.
      agentSessions(this.transport).hide(this.project, session);
    } catch (err) {
      this.early = null;
      if (run === this.run_) this.fail(`The agent did not start: ${message(err)}`);
      return;
    }
    const early = this.early ?? [];
    this.early = null;
    if (run !== this.run_) {
      void this.stopSession(session);
      return;
    }
    this.session = session;
    for (const event of early) this.apply(event);
  }

  /** Stops a look back that works; what it found so far stays. */
  stop(): void {
    this.run_++;
    this.early = null;
    const session = this.session;
    this.session = null;
    if (session) void this.stopSession(session);
    if (this.phase === "working") this.phase = this.allow.length ? "done" : "idle";
  }

  /** Always allows the commands `suggestion` covers, as "Always allow" on an approval does. */
  async addAllow(suggestion: AllowSuggestion): Promise<boolean> {
    if (this.adding) return false;
    this.adding = suggestion.command;
    this.error = null;
    try {
      await this.transport.call({
        method: "stats.allow",
        params: { project: this.project, command: suggestion.command },
      });
      this.allow = this.allow.filter((a) => a !== suggestion);
      return true;
    } catch (err) {
      this.error = `It was not added: ${message(err)}`;
      return false;
    } finally {
      this.adding = null;
    }
  }

  /** Adds `rule` under "Rules" in AGENTS.md. */
  async addRule(rule: ProposedRule): Promise<boolean> {
    if (this.adding) return false;
    this.adding = rule.text;
    this.error = null;
    try {
      await rememberRule(this.transport, this.project, rule.text);
      this.rules = this.rules.filter((r) => r !== rule);
      return true;
    } catch (err) {
      this.error = `${RULES_FILE} was not changed: ${message(err)}`;
      return false;
    } finally {
      this.adding = null;
    }
  }

  skipAllow(suggestion: AllowSuggestion): void {
    this.allow = this.allow.filter((a) => a !== suggestion);
  }

  skipRule(rule: ProposedRule): void {
    this.rules = this.rules.filter((r) => r !== rule);
  }

  private fail(why: string): void {
    this.error = why;
    this.phase = this.allow.length ? "done" : "idle";
    this.session = null;
  }

  private async stopSession(session: SessionId): Promise<void> {
    try {
      await this.transport.call({ method: "agents.stop", params: { session } });
    } catch {
      // Ended on its own meanwhile.
    }
  }

  private apply(event: CoreEvent): void {
    if (event.type !== "agents.message" && event.type !== "agents.status") return;
    if (this.early) {
      if (this.early.length < 1000) this.early.push(event);
      return;
    }
    if (!this.session || event.data.session !== this.session) return;
    if (event.type === "agents.message") this.take(event.data.message);
    else if (event.data.status.state === "failed") this.fail(`The agent stopped: ${event.data.status.message}`);
    else if (event.data.status.state === "stopped") this.fail("The agent stopped before it answered.");
  }

  private take(msg: AgentMessage): void {
    const session = this.session;
    if (!session) return;
    if (msg.kind === "assistant_text" && !msg.parent) this.answer = msg.text;
    else if (msg.kind === "error") this.fail(`The agent stopped: ${msg.message}`);
    else if (msg.kind === "interrupted") this.fail("The agent was stopped before it answered.");
    else if (msg.kind === "turn_end") {
      this.session = null;
      void this.stopSession(session);
      void this.finish(this.answer);
    }
  }

  private async finish(answer: string): Promise<void> {
    const run = this.run_;
    const read = readRules(answer);
    if (!read.ok) {
      this.fail(`The agent's answer could not be used: ${read.why}`);
      return;
    }
    // Lines AGENTS.md has already are not shown again.
    let have = "";
    try {
      have = (await readText(this.transport, this.project, RULES_FILE))?.text ?? "";
    } catch {
      // Unreadable: every line is shown, and adding one says why it failed.
    }
    if (run !== this.run_) return;
    this.rules = read.rules.filter((r) => !hasRule(have, r.text));
    this.phase = "done";
  }
}
