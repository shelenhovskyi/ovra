// Up in an empty message box brings back the person's earlier messages of
// that conversation, newest first, as a terminal or Claude's own box does;
// Down goes forward and, past the newest, back to the empty box. Any edit
// of a message brought back leaves the history: it is a draft then.

import type { AgentMessage } from "../lib/protocol";

export class MessageHistory {
  /** How far back: -1 is the empty box. */
  #back = -1;
  /** The message shown now, while the box holds it unchanged. */
  #shown: string | null = null;

  /**
   * The box's new text for an Up or Down press in `text` with the caret (or
   * selection) from `from` to `to`, or `null` when the press is not the
   * history's. `sent`: the person's messages, oldest first.
   */
  key(event: KeyboardEvent, text: string, from: number, to: number, sent: readonly string[]): string | null {
    const up = event.code === "ArrowUp";
    if ((!up && event.code !== "ArrowDown") || event.shiftKey || event.altKey || event.metaKey || event.ctrlKey)
      return null;
    if (text !== this.#shown) this.reset();
    // A draft is the person's: only an empty box goes back.
    if (this.#back === -1 && (!up || text !== "")) return null;
    // Within a longer message the arrows move the caret first.
    if (up ? text.slice(0, from).includes("\n") : text.slice(to).includes("\n")) return null;
    const past = distinct(sent);
    const next = this.#back + (up ? 1 : -1);
    if (next >= past.length) return null;
    this.#back = next;
    this.#shown = next === -1 ? null : (past[past.length - 1 - next] ?? null);
    return this.#shown ?? "";
  }

  /** The box was sent or emptied: the next Up starts from the newest again. */
  reset(): void {
    this.#back = -1;
    this.#shown = null;
  }
}

/** `sent` without empty messages and without a message repeated right after itself. */
function distinct(sent: readonly string[]): string[] {
  const out: string[] = [];
  for (const text of sent) if (text.trim() && out.at(-1) !== text) out.push(text);
  return out;
}

/** The person's own messages of a session's conversation, oldest first. */
export function personMessages(messages: readonly AgentMessage[]): string[] {
  return messages.flatMap((m) => (m.kind === "user_text" && m.from === "person" ? [m.text] : []));
}
