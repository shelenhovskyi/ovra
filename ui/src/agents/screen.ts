// The screen of a session that runs in a terminal
// (`docs/specs/claude-terminal-fallback.md`): the core's kept tail first,
// then each `agents.screen` event that is newer, and the person's keys and
// view size back to it.

import type { SessionId, TermSize } from "../lib/protocol";
import type { Transport } from "../lib/transport";

/** Where the screen is drawn: an xterm, in practice. */
export interface ScreenSink {
  write(data: string): void;
  reset(): void;
}

/** Draws `session`'s screen into `sink` until the returned function is called. */
export function attachScreen(transport: Transport, session: SessionId, sink: ScreenSink): () => void {
  let seq: number | null = null;
  const early: { data: string; seq: number }[] = [];
  const stop = transport.onEvent((event) => {
    if (event.type !== "agents.screen" || event.data.session !== session) return;
    if (seq === null) {
      early.push(event.data);
    } else if (event.data.seq > seq) {
      seq = event.data.seq;
      sink.write(event.data.data);
    }
  });
  void transport.call({ method: "agents.screen", params: { session } }).then(
    ({ data }) => {
      sink.reset();
      sink.write(data.data);
      seq = data.seq;
      for (const piece of early) {
        if (piece.seq > seq) {
          seq = piece.seq;
          sink.write(piece.data);
        }
      }
      early.length = 0;
    },
    () => {
      // A session the core forgot shows nothing more.
    },
  );
  return stop;
}

/** Passes the person's keys on; a session that ended takes none. */
export function typeKeys(transport: Transport, session: SessionId, data: string): void {
  void transport.call({ method: "agents.screen_input", params: { session, data } }).catch(() => undefined);
}

export function resizeScreen(transport: Transport, session: SessionId, size: TermSize): void {
  void transport.call({ method: "agents.screen_resize", params: { session, size } }).catch(() => undefined);
}
