// Terminals agents opened for interactive commands (`term_open`): the
// task's Terminal tab shows them live. The person takes one over by typing
// in it (or with Take over); the agent's keys then wait until they give it
// back. One per transport.

import { unowned } from "../kit/unowned.svelte";
import type { AgentTerminal, CoreEvent, SessionId, TerminalId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { type TerminalSession, TerminalSessions } from "./sessions.svelte";

/**
 * What xterm sends by itself, no key of the person's, so it takes nothing
 * over: answers about the cursor, device, modes, settings and colours, focus
 * in and out, and mouse reports. (Shift+F3 reads like a cursor answer.)
 */
const REPLY =
  // biome-ignore lint/suspicious/noControlCharactersInRegex: matching terminal escapes is the point.
  /^(\x1b\[[\d;?>]*[Rcn]|\x1b\[[IO]|\x1b\[\??[\d;]*\$y|\x1bP[^\x1b]*\x1b\\|\x1b\][\d;]*;rgb:[\da-f/]*(\x07|\x1b\\)|\x1b\[<[\d;]*[Mm]|\x1b\[M[\s\S]{3})+$/i;

/** A terminal tab whose keys take the agent's terminal over first. */
class Driven extends TerminalSessions {
  constructor(
    transport: Transport,
    private readonly owner: AgentTerminals,
  ) {
    super(transport, null);
  }

  override input(session: TerminalSession, data: string): void {
    const terminal = session.coreId ? this.owner.byId(session.coreId) : undefined;
    if (terminal && !terminal.taken && !REPLY.test(data)) this.owner.take(terminal, true);
    super.input(session, data);
  }
}

export class AgentTerminals {
  readonly #transport: Transport;
  /** Every agent's open terminal, as the core last told. */
  list = $state<AgentTerminal[]>([]);
  readonly sessions: TerminalSessions;
  readonly #views = new Map<TerminalId, TerminalSession>();

  constructor(transport: Transport) {
    this.#transport = transport;
    this.sessions = new Driven(transport, this);
    this.sessions.listen();
    transport.onEvent((event) => this.#onEvent(event));
    void this.load();
  }

  byId(id: TerminalId): AgentTerminal | undefined {
    return this.list.find((t) => t.id === id);
  }

  /** The terminals of `sessions` (a task and its parts), newest last, each with its view. */
  of(sessions: readonly SessionId[]): { terminal: AgentTerminal; view: TerminalSession }[] {
    return this.list.flatMap((terminal) => {
      const view = this.#views.get(terminal.id);
      return sessions.includes(terminal.session) && view ? [{ terminal, view }] : [];
    });
  }

  async load(): Promise<void> {
    try {
      const { data } = await this.#transport.call({ method: "terminals.agents" });
      this.#set(data.terminals);
    } catch {
      // A core without agents' terminals has none.
    }
  }

  /** The person takes `terminal` over, or gives it back to the agent. */
  take(terminal: AgentTerminal, taken: boolean): void {
    // Said at once, so the next key does not ask again.
    this.#set(this.list.map((t) => (t.id === terminal.id ? { ...t, taken } : t)));
    this.#transport
      .call({ method: "terminals.take", params: { id: terminal.id, taken } })
      .catch(() => void this.load());
  }

  /** Stops what runs in it; the agent hears so at its next key. */
  close(terminal: AgentTerminal): void {
    const view = this.#views.get(terminal.id);
    this.#views.delete(terminal.id);
    this.#set(this.list.filter((t) => t.id !== terminal.id));
    // Closing the tab closes the terminal in the core.
    if (view) this.sessions.close(view);
  }

  #set(terminals: AgentTerminal[]): void {
    this.list = terminals;
    for (const terminal of terminals) {
      if (!this.#views.has(terminal.id)) {
        this.#views.set(terminal.id, this.sessions.adopt(terminal.project, terminal.id, terminal.description));
      }
    }
    for (const [id, view] of this.#views) {
      if (terminals.some((t) => t.id === id)) continue;
      // The agent closed it: the tab goes, the core already forgot it.
      this.#views.delete(id);
      this.sessions.drop(view);
    }
  }

  #onEvent(event: CoreEvent): void {
    if (event.type === "terminals.agents") this.#set(event.data.terminals);
    else if (event.type === "info.resync") void this.load();
  }
}

const instances = new WeakMap<Transport, AgentTerminals>();

export function agentTerminals(transport: Transport): AgentTerminals {
  let found = instances.get(transport);
  if (!found) {
    found = unowned(() => new AgentTerminals(transport));
    instances.set(transport, found);
  }
  return found;
}
