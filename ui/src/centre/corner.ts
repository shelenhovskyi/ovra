// The button at the centre's top right that opens the side
// (docs/specs/redesign-list.md, section 1): "Changes 30" once the task has
// changes, "Activity" before that. Hidden while the side is open, on any tab:
// the side's rail and its own header are beside it then, and say it once.

import type { Side, SideTab } from "../shell/workspace.svelte";

export type Corner = { label: string; count: number | null; tab: SideTab; open: boolean };

export function cornerButton(changes: number, side: Side): Corner {
  const tab: SideTab = changes > 0 ? "changes" : "activity";
  return {
    label: changes > 0 ? "Changes" : "Activity",
    count: changes > 0 ? changes : null,
    tab,
    open: side.open,
  };
}
