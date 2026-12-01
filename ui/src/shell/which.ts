// The temporary switch between today's window and the board
// (docs/specs/redesign-board.md, S1; ADR 0020). One stored choice, read once
// when the window starts; changing it reloads the window. The switch and this
// file go when the old window does (X2).

import { registerCommand } from "../keys/commands";

export type Which = "classic" | "board";

const KEY = "ovra.ui";

function storage(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

/** The window to mount: the board only when it was chosen. */
export function whichShell(store = storage()): Which {
  try {
    return store?.getItem(KEY) === "board" ? "board" : "classic";
  } catch {
    return "classic";
  }
}

/** Stores `which` as the window to mount from now on. */
export function chooseShell(which: Which, store = storage()): void {
  try {
    if (which === "board") store?.setItem(KEY, which);
    else store?.removeItem(KEY);
  } catch {
    // Blocked storage: the window stays as it is.
  }
}

/** The palette's way to the other window; `reload` starts the window again. */
export function registerShellSwitch(current: Which, reload = () => location.reload()): () => void {
  const other: Which = current === "board" ? "classic" : "board";
  return registerCommand({
    id: "view.switch_window",
    title: other === "board" ? "Use the new board (preview)" : "Use the classic window",
    category: "View",
    keywords: ["board", "redesign", "preview", "classic", "old"],
    run: () => {
      chooseShell(other);
      reload();
    },
  });
}
