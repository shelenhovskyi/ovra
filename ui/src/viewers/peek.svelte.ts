// Quick look at a file from a conversation (owner, 2026-12-06): while the
// side is closed and the conversation is the only thing in the centre, a
// file link opens the file over the conversation instead of pushing the side
// open; Space or Esc closes it, "Open beside" opens it in the side as a link
// does while the side is open. With the side open, links open beside as
// before.

import type { FileContent } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import type { Workspace } from "../shell/workspace.svelte";

/** A file shown over the conversation. */
export type Peek = {
  /** Project-relative path, for the heading. */
  path: string;
  /** The line the link points at, 1-based. */
  line: number | null;
  /** Reads the file as it is now: the project's own, or the task's copy's. */
  read: () => Promise<FileContent>;
  /** Opens the file in the side, as the link does while the side is open; none for a picture with no file to open (what an agent looked at). */
  beside?: () => void;
  /** A file outside the project (`path` is absolute): opens in its own app, or shows in the file manager. */
  outside?: { open: () => Promise<unknown>; reveal: () => Promise<unknown> };
};

class Peeking {
  shown = $state.raw<Peek | null>(null);

  show(peek: Peek): void {
    this.shown = peek;
  }

  close(): void {
    this.shown = null;
  }

  /** Opens the shown file in the side and closes the look. */
  openBeside(): void {
    const peek = this.shown;
    this.shown = null;
    peek?.beside?.();
  }
}

export const peeking = new Peeking();

/** Whether a file link should open over the conversation: the side is closed, so opening it would shift the window. */
export function peeks(workspace: Pick<Workspace, "side">): boolean {
  return !workspace.side.open;
}

/**
 * A file outside the project that an agent linked (its note or draft in a
 * temporary folder): it has no place beside, so it always shows over the
 * conversation, with its own app and the file manager a press away.
 */
export function peekOutside(transport: Pick<Transport, "call">, path: string, line: number | null): void {
  peeking.show({
    path,
    line,
    read: async () => (await transport.call({ method: "fs.read_outside", params: { path } })).data,
    outside: {
      open: () => transport.call({ method: "open.default_outside", params: { path } }),
      reveal: () => transport.call({ method: "open.reveal_outside", params: { path } }),
    },
  });
}
