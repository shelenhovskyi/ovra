// The commands the new window adds (docs/specs/redesign-board.md, P0-6, and
// redesign-list.md, C0-5): ids, titles and default keys in one table, so the
// areas that run them agree with each other and with Settings > Keyboard. The
// area that owns a command registers it with `registerBoardCommand`:
// `needs.next` in needs/, the `review.*` ones in review/, the `sheet.*` ones
// in sheet/, `side.toggle` and `side.expand` in side/, `layout.*` in shell/ListShell.svelte, `go.*` in shell/go-back.svelte.ts.
// Keys that stay with the commands they have: Mod+N `agents.new_session` (in
// the list layout, the "Tell the Coordinator" box), Mod+K `palette.search`,
// Mod+, `settings.open`. Esc is not a command: `escapeInnermost` below.

import type { Workspace } from "../shell/workspace.svelte";
import { type Command, registerCommand } from "./commands";

export const BOARD_COMMANDS = {
  // In the editor Mod+[ and Mod+] indent, as in other editors; files keep their own Go back keys.
  "go.back": { title: "Go back", keys: "Mod+[", category: "Go" },
  "go.forward": { title: "Go forward", keys: "Mod+]", category: "Go" },
  "needs.next": { title: "Next task that needs you", keys: "Mod+J", category: "Go" },
  "needs.next_part": { title: "Next agent of this task that needs you", keys: "Alt+J", category: "Go" },
  "review.keep": { title: "Keep changes", keys: "Mod+Shift+K", where: "Review", category: "Review" },
  "review.show_changes": { title: "Show changes", keys: "Mod+Shift+D", where: "Review", category: "Review" },
  "review.ask": { title: "Ask for changes", where: "Review", category: "Review" },
  "review.discard": { title: "Discard changes", where: "Review", category: "Review" },
  "review.next_file": { title: "Next file", keys: "Alt+ArrowDown", where: "Review", category: "Review" },
  "review.prev_file": { title: "Previous file", keys: "Alt+ArrowUp", where: "Review", category: "Review" },
  "sheet.close": { title: "Close task or view", category: "View" },
  "side.toggle": { title: "Show or hide the side", keys: "Alt+Mod+B", category: "View" },
  "layout.list": { title: "Show or hide the task list", keys: "Mod+B", category: "View" },
  "layout.centre": { title: "Show or hide the conversation", keys: "Mod+Shift+C", category: "View" },
  "side.expand": { title: "Expand or collapse the side", keys: "Mod+Shift+Enter", category: "View" },
  "side.tabs": { title: "Choose side tabs", category: "View" },
} as const satisfies Record<string, Omit<Command, "id" | "run">>;

export type BoardCommandId = keyof typeof BOARD_COMMANDS;

/** Registers board command `id` to do `run`; returns a function that unregisters it. */
export function registerBoardCommand(id: BoardCommandId, run: Command["run"]): () => void {
  return registerCommand({ id, ...BOARD_COMMANDS[id], run });
}

/**
 * Esc in the list layout closes the innermost thing: the "Tell the
 * Coordinator" box (`closeBox`, true when it was open), then a widened side,
 * then the side. False when there was nothing to close, so Esc goes on.
 */
export function escapeInnermost(workspace: Workspace, closeBox: () => boolean = () => false): boolean {
  return closeBox() || workspace.stepBackSide();
}
