// Tells the core what this window shows (`projects.set_shown`): its project
// blocks in order and the tasks it hid (archived by the person or on their
// own), so the phone lists the same tasks (`ui/src/mobile/tasks.ts`). Sent
// after the blocks of the last session came back and their tasks were read, on each change, and again
// after a reconnect (the core keeps it only while it runs).

import type { SessionId, SessionInfo, Shown } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import type { OpenProjects } from "./open-projects.svelte";

/** The sessions the window knows and the ones it hid. */
type Sessions = { readonly closed: ReadonlySet<SessionId>; readonly byId: ReadonlyMap<SessionId, SessionInfo> };

/** What `blocks` and `sessions` show now. */
export function shownNow(blocks: Pick<OpenProjects, "list">, sessions: Sessions): Shown {
  return {
    projects: blocks.list.map((p) => p.id),
    hidden: [...sessions.closed].filter((id) => sessions.byId.has(id)).sort(),
  };
}

/** Starts telling, for as long as the component that calls it lives; `ready` settles once the blocks came back and their tasks were read. */
export function reportShown(
  transport: Transport,
  blocks: Pick<OpenProjects, "list">,
  sessions: Sessions,
  ready: Promise<unknown>,
): void {
  let started = $state(false);
  let again = $state(0);
  let last = "";
  void ready.finally(() => {
    started = true;
  });
  const off = transport.onStatus?.((status) => {
    if (status !== "open") return;
    last = "";
    again++;
  });
  $effect(() => off);
  $effect(() => {
    void again;
    if (!started) return;
    const shown = shownNow(blocks, sessions);
    const key = JSON.stringify(shown);
    if (key === last) return;
    last = key;
    transport.call({ method: "projects.set_shown", params: { shown } }).catch(() => {
      // An older core does not know it: the phone shows every project.
      last = "";
    });
  });
}
