// "Make with an agent" (Settings > Themes): the person describes a look or
// drops a screenshot, a read-only agent answers with a theme file, Ovra
// checks it and shows it on the whole window until the person keeps or
// discards it. The conversation goes on for changes ("warmer", "less
// blue"). When a theme fails the readability checks, the agent is asked
// once to fix it; what still fails after that Ovra fixes itself.

import { attachFiles } from "../agents/attach";
import { agentSessions } from "../agents/sessions.svelte";
import type { AgentMessage, ContextItem, CoreEvent, ProjectId, SessionId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { fixPrompt, readAnswer, themePrompt } from "./agent-prompt";
import { checkTheme, fixTheme } from "./checks";
import { look, newId } from "./look.svelte";
import type { Theme } from "./themes";

export type Line = { who: "you" | "agent"; text: string; images?: number };
export type Phase = "idle" | "working" | "ready";

function message(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

export class ThemeAgent {
  lines = $state<Line[]>([]);
  phase = $state<Phase>("idle");
  /** The theme the agent made last, shown on the window while `phase` is "ready". */
  draft = $state<Theme | null>(null);
  /** Colours Ovra moved after the agent, for readability. */
  fixed = $state(0);
  error = $state<string | null>(null);

  private session: SessionId | null = null;
  private answer = "";
  private asked = false;
  /** The answer the agent was asked to fix, shown (fixed by Ovra) if its fix holds no theme. */
  private first: { theme: Theme; words: string } | null = null;
  private early: CoreEvent[] | null = null;
  private readonly off: () => void;

  constructor(
    private readonly transport: Transport,
    private readonly project: ProjectId,
  ) {
    this.off = transport.onEvent((event) => this.apply(event));
  }

  dispose(): void {
    this.off();
    this.discard();
    const session = this.session;
    this.session = null;
    if (session) void this.call("agents.stop", session);
  }

  /** Sends the person's words and images: the first message starts the agent. */
  async send(text: string, files: File[] = []): Promise<void> {
    const words = text.trim();
    if ((!words && !files.length) || this.phase === "working") return;
    this.error = null;
    this.phase = "working";
    this.lines = [...this.lines, { who: "you", text: words, images: files.length || undefined }];
    let context: ContextItem[] = [];
    try {
      if (files.length)
        context = (await attachFiles(this.transport, this.project, files)).map((path) => ({ kind: "image", path }));
    } catch (err) {
      this.fail(`The image was not added: ${message(err)}`);
      return;
    }
    this.answer = "";
    this.asked = false;
    this.first = null;
    if (this.session) {
      try {
        await this.transport.call({ method: "agents.send", params: { session: this.session, text: words, context } });
      } catch (err) {
        this.fail(`The agent did not get it: ${message(err)}`);
      }
      return;
    }
    this.early = [];
    try {
      const current = this.draft ?? (look.chosen.id === "paper" ? null : look.chosen);
      const reply = await this.transport.call({
        method: "agents.start",
        params: {
          project: this.project,
          agent: "claude",
          mode: "research",
          prompt: themePrompt(words || "Make a theme that looks like the image.", current),
          context,
          account: null,
          // A look needs no web search, and the person's words go nowhere else.
          no_web: true,
        },
      });
      this.session = reply.data.id;
      // The conversation is here, beside the theme: it stays out of the task list.
      agentSessions(this.transport).hide(this.project, reply.data.id);
    } catch (err) {
      this.early = null;
      this.fail(`The agent did not start: ${message(err)}`);
      return;
    }
    const early = this.early ?? [];
    this.early = null;
    for (const event of early) this.apply(event);
  }

  /** Whether the draft is still the theme on the window (choosing or editing another ends it). */
  get shown(): boolean {
    return this.phase === "ready" && this.draft !== null && look.preview?.id === "draft";
  }

  /** Makes the draft the chosen theme, one of the person's own. */
  keep(): Theme | null {
    if (!this.draft || !this.shown) return null;
    const own = look.keep({ ...this.draft, id: newId() });
    look.choose(own.id);
    this.draft = null;
    this.phase = "idle";
    return own;
  }

  /** Back to the chosen theme. */
  discard(): void {
    if (this.draft) look.preview = null;
    this.draft = null;
    if (this.phase === "ready") this.phase = "idle";
  }

  private fail(why: string): void {
    this.error = why;
    this.phase = this.draft ? "ready" : "idle";
  }

  private async call(method: "agents.stop", session: SessionId): Promise<void> {
    try {
      await this.transport.call({ method, params: { session } });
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
    else if (event.data.status.state === "failed") {
      this.session = null;
      this.fail(`The agent stopped: ${event.data.status.message}`);
    } else if (event.data.status.state === "stopped" && this.phase === "working") {
      this.session = null;
      this.fail("The agent stopped before it answered.");
    }
  }

  private take(msg: AgentMessage): void {
    if (msg.kind === "assistant_text" && !msg.parent) this.answer = msg.text;
    else if (msg.kind === "error") this.fail(`The agent stopped: ${msg.message}`);
    else if (msg.kind === "interrupted") this.fail("The agent was stopped before it answered.");
    else if (msg.kind === "turn_end" && this.phase === "working") this.finish(this.answer);
  }

  private finish(answer: string): void {
    const read = readAnswer(answer);
    const first = this.first;
    this.first = null;
    if (!read.theme && first) {
      if (read.words) this.lines = [...this.lines, { who: "agent", text: read.words }];
      this.show(first.theme, first.words);
      return;
    }
    if (!read.theme) {
      if (read.words) this.lines = [...this.lines, { who: "agent", text: read.words }];
      this.fail(read.why ?? "The agent's answer held no theme.");
      return;
    }
    const problems = checkTheme(read.theme);
    if (problems.length && !this.asked && this.session) {
      // The agent fixes its own theme first, once; the person sees only the result.
      this.asked = true;
      this.answer = "";
      this.first = { theme: read.theme, words: read.words };
      const session = this.session;
      void this.transport
        .call({
          method: "agents.send",
          params: { session, text: fixPrompt(problems.map((p) => `${p.scheme}: ${p.what} (${p.how})`)) },
        })
        .catch(() => {
          this.first = null;
          this.show(read.theme as Theme, read.words);
        });
      return;
    }
    this.show(read.theme, read.words);
  }

  private show(theme: Theme, words: string): void {
    const before = checkTheme(theme).length;
    const fixed = before ? fixTheme(theme) : theme;
    this.fixed = before ? before - checkTheme(fixed).length : 0;
    this.draft = { ...fixed, id: "draft" };
    look.preview = this.draft;
    this.lines = [...this.lines, { who: "agent", text: words || `Here is ${theme.name}.` }];
    this.phase = "ready";
  }
}
