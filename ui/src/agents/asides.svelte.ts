// Side questions about running tasks (`docs/specs/side-questions.md`): the
// person asks with `/btw`, the agent answers from its conversation so far in
// a branch the session never sees, and its turn goes on. Answers live here
// until closed; nothing is kept.

import { SvelteMap } from "svelte/reactivity";
import type { SessionId } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";

export type Aside = {
  id: number;
  question: string;
  /** null while the agent answers. */
  answer: string | null;
  error: string | null;
};

export class Asides {
  private readonly bySession = new SvelteMap<SessionId, Aside[]>();
  private next = 1;

  constructor(private readonly transport: Transport) {}

  /** The session's side questions, oldest first. */
  of(session: SessionId): Aside[] {
    return this.bySession.get(session) ?? [];
  }

  /** Whether the session's agent is answering one now: one at a time. */
  answering(session: SessionId): boolean {
    return this.of(session).some((a) => a.answer === null && a.error === null);
  }

  async ask(session: SessionId, question: string): Promise<void> {
    const id = this.next++;
    this.bySession.set(session, [...this.of(session), { id, question, answer: null, error: null }]);
    const settle = (change: Partial<Aside>) => {
      const list = this.bySession.get(session);
      // Closed meanwhile: the answer is dropped.
      if (!list?.some((a) => a.id === id)) return;
      this.bySession.set(
        session,
        list.map((a) => (a.id === id ? { ...a, ...change } : a)),
      );
    };
    try {
      const { data } = await this.transport.call({ method: "agents.aside", params: { session, question } });
      settle({ answer: data.answer });
    } catch (e) {
      settle({ error: e instanceof CoreError ? e.error.message : e instanceof Error ? e.message : String(e) });
    }
  }

  close(session: SessionId, id: number): void {
    const left = this.of(session).filter((a) => a.id !== id);
    if (left.length > 0) this.bySession.set(session, left);
    else this.bySession.delete(session);
  }
}

const perTransport = new WeakMap<Transport, Asides>();

/** The side questions of `transport`'s sessions, shared by every panel. */
export function asides(transport: Transport): Asides {
  let found = perTransport.get(transport);
  if (!found) {
    found = new Asides(transport);
    perTransport.set(transport, found);
  }
  return found;
}
