// The way into the project's Code sheet (docs/specs/redesign-board.md, K1a).
// Commands that show files, search or git call this before they move focus,
// so in the board they open the Code sheet, and in the old window they leave
// Tasks for Code as before.

import { leaveFocus } from "../focus/mode.svelte";
import { sheetKey, sheetMemory } from "../sheet/memory.svelte";
import type { SidebarView, Workspace } from "../shell/workspace.svelte";

/**
 * Shows the project's Code with `pane` in its side, if a project is open:
 * beside the board, or as a page over the whole window, as last chosen in
 * Board | Both | Code (`wide`; left out, the last choice stays). Opened from
 * a task's sheet, closing it goes back to that task.
 */
export function showCode(
  workspace: Pick<Workspace, "sidebar" | "project" | "place" | "openSheet">,
  pane?: SidebarView,
  wide?: boolean,
): void {
  leaveFocus();
  if (pane) workspace.sidebar = pane;
  if (!workspace.project) return;
  if (wide !== undefined) sheetMemory.set(sheetKey({ kind: "code" }), { wide });
  if (workspace.place.sheet?.kind !== "code") workspace.openSheet({ kind: "code" });
}

/** Board | Both | Code's Board: Code put away, and a sheet that hid the board beside it again. */
export function showBoard(workspace: Workspace): void {
  const sheet = workspace.place.sheet;
  if (sheet?.kind === "code") workspace.closeSheet();
  else if (sheet && sheetMemory.of(sheetKey(sheet)).wide) sheetMemory.set(sheetKey(sheet), { wide: false });
}

/** Which of Board | Both | Code shows now. */
export function shownView(workspace: Workspace): "board" | "both" | "code" {
  if (workspace.place.sheet?.kind !== "code") return "board";
  return sheetMemory.of(sheetKey({ kind: "code" })).wide ? "code" : "both";
}
