// Tool servers' screens in task conversations (MCP Apps, ADR 0041): the
// screens the core showed, per session, read once per session and kept by
// `apps.shown` and `apps.closed`. Which run: where the network is limited
// none until the person's press for that server; of the rest, the newest 3
// of a session, and any the person opened again. One instance per transport.

import { SvelteMap, SvelteSet } from "svelte/reactivity";
import type { Screen, ScreenId, SessionId } from "../lib/protocol";
import type { Transport } from "../lib/transport";

/** Screens of a session that run at once; older ones fold. */
export const LIVE = 3;

export class Screens {
  readonly bySession = new SvelteMap<SessionId, Screen[]>();
  /** `<session>/<server>` the person let run where the network is limited. */
  private readonly allowed = new SvelteSet<string>();
  /** Folded screens the person opened again. */
  private readonly opened = new SvelteSet<ScreenId>();
  private readonly asked = new Set<SessionId>();

  constructor(private readonly transport: Transport) {
    transport.onEvent((event) => {
      if (event.type === "apps.shown") this.put(event.data);
      if (event.type === "apps.closed") {
        const screens = this.bySession.get(event.data.session);
        if (screens) {
          this.bySession.set(
            event.data.session,
            screens.map((s) => ({ ...s, closed: true })),
          );
        }
      }
    });
  }

  /** Reads a session's screens once (a reopened conversation finds them). */
  load(session: SessionId): void {
    if (this.asked.has(session)) return;
    this.asked.add(session);
    void this.transport
      .call({ method: "apps.list", params: { session } })
      .then(({ data }) => {
        for (const screen of data) this.put(screen);
      })
      .catch(() => {
        // A core without screens shows none.
      });
  }

  /** The screen under tool call `toolUseId`, if it has one. */
  of(session: SessionId, toolUseId: string): Screen | null {
    return this.bySession.get(session)?.find((s) => s.tool_use_id === toolUseId) ?? null;
  }

  /** Whether `screen` runs now, or waits for a press. */
  runs(screen: Screen): boolean {
    if (screen.ask_first && !this.allowed.has(`${screen.session}/${screen.server}`)) return false;
    if (this.opened.has(screen.id)) return true;
    const all = this.bySession.get(screen.session) ?? [];
    return all.slice(-LIVE).some((s) => s.id === screen.id);
  }

  /** The person's press: this screen runs, and where it asked first, every screen of its server in the task. */
  show(screen: Screen): void {
    if (screen.ask_first) this.allowed.add(`${screen.session}/${screen.server}`);
    this.opened.add(screen.id);
  }

  private put(screen: Screen): void {
    const known = this.bySession.get(screen.session) ?? [];
    const others = known.filter((s) => s.id !== screen.id);
    this.bySession.set(
      screen.session,
      [...others, screen].sort((a, b) => Number(a.id) - Number(b.id)),
    );
  }
}

const instances = new WeakMap<Transport, Screens>();

export function screens(transport: Transport): Screens {
  let found = instances.get(transport);
  if (!found) {
    found = new Screens(transport);
    instances.set(transport, found);
  }
  return found;
}
