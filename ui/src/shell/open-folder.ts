// "Open a folder…" from anywhere: Mod+O's command, which the tree registers,
// shows the system's folder dialog or, where there is none, Ovra's folder browser.

import { listCommands } from "../keys/commands";

/** Mod+O's command: the system's folder dialog, else Ovra's folder browser. */
export function folderDialogCommand() {
  return listCommands().find((c) => c.id === "tree.open_folder");
}

/** Asks for a folder to open as a project; the open project stays until it opens. */
export async function openAnotherFolder(): Promise<void> {
  await folderDialogCommand()?.run();
}
