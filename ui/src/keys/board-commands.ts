// The commands the board adds (docs/specs/redesign-board.md, P0-6): ids,
// titles and default keys in one table, so the areas that run them agree with
// each other and with Settings > Keyboard. The area that owns a command
// registers it with `registerBoardCommand`: `needs.next` in needs/, the
// `review.*` ones in review/, the `sheet.*` ones in sheet/.
// Keys that stay with the commands they have: Mod+N `agents.new_session`,
// Mod+K `palette.search`, Mod+, `settings.open`.

import { type Command, registerCommand } from "./commands";

export const BOARD_COMMANDS = {
  "needs.next": { title: "Next thing that needs you", keys: "Mod+J", category: "Go" },
  "review.keep": { title: "Keep changes", keys: "Mod+Shift+K", where: "Review", category: "Review" },
  "review.next_file": { title: "Next file", keys: "Alt+ArrowDown", where: "Review", category: "Review" },
  "review.prev_file": { title: "Previous file", keys: "Alt+ArrowUp", where: "Review", category: "Review" },
  "sheet.hide_board": { title: "Hide or show the board", category: "View" },
  "view.board_or_code": { title: "Switch between Board and Code", keys: "Mod+B", category: "View" },
  "sheet.close": { title: "Close task or view", category: "View" },
} as const satisfies Record<string, Omit<Command, "id" | "run">>;

export type BoardCommandId = keyof typeof BOARD_COMMANDS;

/** Registers board command `id` to do `run`; returns a function that unregisters it. */
export function registerBoardCommand(id: BoardCommandId, run: Command["run"]): () => void {
  return registerCommand({ id, ...BOARD_COMMANDS[id], run });
}
