// Editor side of the highlight worker: numbered documents and requests.

import type { FoundTest, FromWorker, LanguageSource, Port, Span, TextChange, ToWorker } from "./protocol";

export class HighlightClient {
  private nextDoc = 1;
  private nextRequest = 1;
  private readonly pending = new Map<number, { resolve: (reply: FromWorker) => void; reject: (err: Error) => void }>();

  constructor(private readonly port: Port<FromWorker, ToWorker>) {
    port.onmessage = ({ data: reply }) => {
      const waiter = this.pending.get(reply.id);
      if (!waiter) return;
      this.pending.delete(reply.id);
      if (reply.type === "failed") waiter.reject(new Error(reply.message));
      else waiter.resolve(reply);
    };
  }

  open(language: LanguageSource, text: string): HighlightedDoc {
    const doc = this.nextDoc++;
    this.port.postMessage({ type: "open", doc, language, text });
    return {
      edit: (changes) => this.port.postMessage({ type: "edit", doc, changes }),
      highlight: (from, to) =>
        this.ask((id) => ({ type: "highlight", id, doc, from, to })).then((r) => (r.type === "spans" ? r.spans : [])),
      tests: () => this.ask((id) => ({ type: "tests", id, doc })).then((r) => (r.type === "tests" ? r.tests : [])),
      close: () => this.port.postMessage({ type: "close", doc }),
    };
  }

  private ask(message: (id: number) => ToWorker): Promise<FromWorker> {
    return new Promise((resolve, reject) => {
      const id = this.nextRequest++;
      this.pending.set(id, { resolve, reject });
      this.port.postMessage(message(id));
    });
  }
}

/** One document open in the worker. */
export type HighlightedDoc = {
  edit(changes: TextChange[]): void;
  highlight(from: number, to: number): Promise<Span[]>;
  /** The tests the language's tests query finds (none for a language without one). */
  tests(): Promise<FoundTest[]>;
  close(): void;
};
