// A split task's parts for its one decision bar (docs/specs/keep-all-parts.md):
// the parts with changes, in the order the side's part chips show them.

import type { AgentSessions } from "../agents/sessions.svelte";
import { isBusy } from "../agents/status";
import type { ReviewInbox } from "../inbox/reviews.svelte";
import type { SessionId } from "../lib/protocol";
import { taskItems } from "./model";
import type { Part } from "./open-review.svelte";

/** The parts of `lead`'s task that have changes; none for a task that was not split. */
export function splitParts(sessions: AgentSessions, inbox: ReviewInbox, lead: SessionId): () => Part[] {
  return () =>
    sessions
      .workers(lead)
      .filter((session) => taskItems(session, inbox.items).length > 0)
      .map((session) => {
        const role = sessions.roles.get(session);
        return {
          session,
          name: role?.kind === "worker" ? role.name : sessions.name(session),
          working: isBusy(sessions.byId.get(session)?.status ?? null),
        };
      });
}
