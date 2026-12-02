// The project's one Code in the list layout (docs/specs/redesign-list.md, SD):
// the window mounts `CodeSheet` once and keeps it, hidden, while the side is
// closed, so its panels' commands and keys (Mod+Shift+F, Ctrl+Shift+G, the
// terminal) work from anywhere and their state stays. The side's Files tab of
// the project lends it a place: `codeSlot` moves the Code there and back home.

export const codeHost = $state<{
  home: HTMLElement | null;
  node: HTMLElement | null;
  /** The Code's terminal drawer shows. */
  terminalOpen: boolean;
  /** Shows the drawer with a shell, focused; null until the Code is mounted. */
  showTerminal: (() => Promise<void>) | null;
}>({ home: null, node: null, terminalOpen: false, showTerminal: null });

/** An attachment for the element the Code shows in; it goes back home when the element does. */
export function codeSlot(slot: HTMLElement): (() => void) | undefined {
  const node = codeHost.node;
  if (!node) return;
  slot.append(node);
  return () => {
    if (node.parentElement === slot) codeHost.home?.append(node);
  };
}
