// The way into the project's Code sheet (docs/specs/redesign-board.md, K1a).
// Commands that show files, search or git call this before they move focus,
// so in the board they open the Code sheet, and in the old window they leave
// Tasks for Code as before.

import { leaveFocus } from "../focus/mode.svelte";
import { sheetKey, sheetMemory } from "../sheet/memory.svelte";
import type { SidebarView, Workspace } from "../shell/workspace.svelte";

/**
 * Shows the project's Code with `pane` in its side, if a project is open:
 * a page over the whole window (Board | Code in the top bar). Opened from a
 * task's sheet, closing it goes back to that task.
 */
export function showCode(workspace: Workspace, pane?: SidebarView): void {
  leaveFocus();
  if (pane) workspace.sidebar = pane;
  if (!workspace.project) return;
  sheetMemory.set(sheetKey({ kind: "code" }), { wide: true });
  if (workspace.place.sheet?.kind !== "code") workspace.openSheet({ kind: "code" });
}

/** Board | Code's Board: Code put away, and a sheet that hid the board beside it again. */
export function showBoard(workspace: Workspace): void {
  const sheet = workspace.place.sheet;
  if (sheet?.kind === "code") workspace.closeSheet();
  else if (sheet && sheetMemory.of(sheetKey(sheet)).wide) sheetMemory.set(sheetKey(sheet), { wide: false });
}
