// The way into the project's Code (docs/specs/redesign-board.md, K1a).
// Commands that show files, search or git call this before they move focus,
// so the project's Code comes up in the side.

import { leaveFocus } from "../focus/mode.svelte";
import type { SidebarView, Workspace } from "../shell/workspace.svelte";

/** Shows the project's Code with `pane` in its side, if a project is open. */
export function showCode(
  workspace: Pick<Workspace, "sidebar" | "project" | "place" | "openSheet">,
  pane?: SidebarView,
): void {
  leaveFocus();
  if (pane) workspace.sidebar = pane;
  if (!workspace.project) return;
  if (workspace.place.sheet?.kind !== "code") workspace.openSheet({ kind: "code" });
}
