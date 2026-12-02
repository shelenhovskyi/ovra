// What the menu-bar icon and the Dock badge show (`app/src/outside.rs`):
// the Needs you list, each entry as its task's title and what waits, and
// how many agents work. Pure.

import type { SessionId, SessionInfo } from "../lib/protocol";
import type { Attention } from "../lib/transport";
import type { Need } from "../needs/queue";
import { rowText } from "../needs/rows";

/** States in which an agent counts as working; a queued one has not begun. */
const WORKING = new Set<SessionInfo["status"]["state"]>(["preparing", "starting", "working"]);

export function attentionOf(
  needs: readonly Need[],
  sessions: readonly SessionInfo[],
  hidden: ReadonlySet<SessionId>,
  shown: { icon: boolean; badge: boolean },
): Attention {
  const titles = new Map(sessions.map((s) => [s.id, s.title]));
  return {
    icon: shown.icon,
    badge: shown.badge,
    working: sessions.filter((s) => !hidden.has(s.id) && WORKING.has(s.status.state)).length,
    needs: needs.map((need) => {
      const task = titles.get(need.lead)?.trim() || "Untitled task";
      return { key: need.key, title: `${task} · ${rowText(need).line}` };
    }),
  };
}
