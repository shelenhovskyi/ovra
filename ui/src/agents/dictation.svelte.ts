// Dictation into message boxes (docs/specs/on-device.md): the computer
// turns speech into text by itself, and the words land where the caret
// was. One box listens at a time; typing or sending stops it.

import { CoreError, type Transport } from "../lib/transport";

export class Dictation {
  /** Whether the computer can take dictation; false until the core says. */
  can = $state(false);
  /** The box that listens now. */
  listening = $state<string | null>(null);
  /** Why the last listening could not start or go on. */
  problem = $state<string | null>(null);
  private heard: ((text: string) => void) | null = null;

  constructor(private readonly transport: Transport) {
    transport.onEvent((event) => {
      if (event.type === "ondevice.heard") this.heard?.(event.data.text);
      else if (event.type === "ondevice.stopped" && this.listening !== null) {
        this.listening = null;
        this.heard = null;
        this.problem = event.data.problem ?? null;
      }
    });
    transport.call({ method: "ondevice.get" }).then(
      ({ data }) => (this.can = data.dictation),
      () => {},
    );
  }

  /** Starts listening for box `key`, or stops when it listens already. */
  async toggle(key: string, heard: (text: string) => void): Promise<void> {
    if (this.listening === key) {
      this.stop();
      return;
    }
    this.problem = null;
    this.listening = key;
    this.heard = heard;
    try {
      await this.transport.call({ method: "ondevice.listen" });
    } catch (e) {
      if (this.listening === key) {
        this.listening = null;
        this.heard = null;
      }
      this.problem = e instanceof CoreError ? e.error.message : e instanceof Error ? e.message : String(e);
    }
  }

  /** Stops listening; the last words still come, then it ends. */
  stop(): void {
    if (this.listening === null) return;
    this.transport.call({ method: "ondevice.stop" }).catch(() => {});
  }
}

const perTransport = new WeakMap<Transport, Dictation>();

/** Dictation through `transport`, shared by every message box. */
export function dictation(transport: Transport): Dictation {
  let found = perTransport.get(transport);
  if (!found) {
    found = new Dictation(transport);
    perTransport.set(transport, found);
  }
  return found;
}

/** `heard` put between `before` and `after`, a space apart from the text around it. */
export function placed(before: string, heard: string, after: string): string {
  if (heard === "") return before + after;
  const lead = before === "" || /\s$/.test(before) ? "" : " ";
  const tail = after === "" || /^\s/.test(after) ? "" : " ";
  return `${before}${lead}${heard}${tail}${after}`;
}
