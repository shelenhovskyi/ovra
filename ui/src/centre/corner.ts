// The button at the centre's top right that opens the side
// (docs/specs/redesign-list.md, section 1): "Changes 30" once the task has
// changes, "Activity" before that; pressed while the side shows that tab.

import type { Side, SideTab } from "../shell/workspace.svelte";

export type Corner = { label: string; count: number | null; tab: SideTab; open: boolean };

export function cornerButton(changes: number, side: Side): Corner {
  const tab: SideTab = changes > 0 ? "changes" : "activity";
  return {
    label: changes > 0 ? "Changes" : "Activity",
    count: changes > 0 ? changes : null,
    tab,
    open: side.open && side.tab === tab,
  };
}
