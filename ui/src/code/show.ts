// The way into the project's Code sheet (docs/specs/redesign-board.md, K1a).
// Commands that show files, search or git call this before they move focus,
// so in the board they open the Code sheet, and in the old window they leave
// Tasks for Code as before.

import { leaveFocus } from "../focus/mode.svelte";
import type { SidebarView, Workspace } from "../shell/workspace.svelte";

/**
 * Shows the project's Code sheet with `pane` in its side, if a project is
 * open. Opened from a task's sheet, closing it goes back to that task.
 */
export function showCode(workspace: Workspace, pane?: SidebarView): void {
  leaveFocus();
  if (pane) workspace.sidebar = pane;
  if (workspace.project && workspace.place.sheet?.kind !== "code") workspace.openSheet({ kind: "code" });
}
