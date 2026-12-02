// The temporary switch between the new window (the default) and the classic one
// (docs/specs/redesign-board.md, S1; redesign-list.md, W; ADR 0020). One
// stored choice, read once when the window starts; changing it reloads the
// window. "new" is the list layout; "board" still mounts the board, with no way
// to it in the palette, for the checks written against it until phase C3. The
// switch and this file go when the old window does (X2).

import { registerCommand } from "../keys/commands";

export type Which = "classic" | "new" | "board";

const KEY = "ovra.ui";

function storage(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

/** The window to mount: the new one unless another was chosen. */
export function whichShell(store = storage()): Which {
  try {
    const stored = store?.getItem(KEY);
    return stored === "classic" || stored === "board" ? stored : "new";
  } catch {
    return "new";
  }
}

/** Stores `which` as the window to mount from now on. */
export function chooseShell(which: Which, store = storage()): void {
  try {
    if (which !== "new") store?.setItem(KEY, which);
    else store?.removeItem(KEY);
  } catch {
    // Blocked storage: the window stays as it is.
  }
}

/** The palette's way to the other window; `reload` starts the window again. */
export function registerShellSwitch(current: Which, reload = () => location.reload()): () => void {
  const other: Which = current === "classic" ? "new" : "classic";
  return registerCommand({
    id: "view.switch_window",
    title: other === "new" ? "Use the new window (preview)" : "Use the classic window",
    category: "View",
    keywords: ["new", "list", "redesign", "preview", "classic", "old"],
    run: () => {
      chooseShell(other);
      reload();
    },
  });
}
