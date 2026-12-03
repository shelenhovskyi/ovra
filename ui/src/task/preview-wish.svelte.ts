// Which dev server the side's Preview should show next: the one the person
// pressed "Open preview" for, or the one an agent asked to show
// (`open_in_ui`, `orchestration.show` with a server). Preview takes it once.
//
// An agent never moves the person: its server opens beside the task only
// while the person looks at that task, and never takes the focus (as the
// review inbox once did); otherwise the task's "Open preview" line waits.

import type { CoreEvent, SessionId } from "../lib/protocol";
import type { ServerId } from "../lib/protocol/servers";
import type { Selected, Side } from "../shell/workspace.svelte";

export const previewWish = $state<{
  session: SessionId | null;
  server: ServerId | null;
}>({
  session: null,
  server: null,
});

/** Asks the Preview of `session` to show `server` (any of its ready ones when null). */
export function wantPreview(session: SessionId, server: ServerId | null): void {
  previewWish.session = session;
  previewWish.server = server;
}

/** The server Preview of `session` should show now, taken once; `undefined` when nothing is asked for it. */
export function takeWish(session: SessionId): ServerId | null | undefined {
  if (previewWish.session !== session) return undefined;
  const server = previewWish.server;
  previewWish.session = null;
  previewWish.server = null;
  return server;
}

/**
 * What an agent's `orchestration.show` of a server does to the side: the patch that opens it on the task's
 * Preview, or null when the person looks elsewhere (another project, another task).
 */
export function shownServer(event: CoreEvent, project: string | null, selected: Selected): Partial<Side> | null {
  if (event.type !== "orchestration.show" || event.data.target.kind !== "server") return null;
  if (event.data.project !== project || event.data.target.session !== selected) return null;
  wantPreview(event.data.target.session, event.data.target.id);
  return { open: true, tab: "preview", scope: "task" };
}
