// The project's one Code in the list layout (docs/specs/redesign-list.md, SD):
// the window mounts `CodeSheet` once and keeps it, hidden, while the side is
// closed, so its panels' commands and keys (Mod+Shift+F, Ctrl+Shift+G, the
// terminal) work from anywhere and their state stays. The side's Files tab of
// the project lends it a place: `codeSlot` moves the Code there and back home.
// On the side's Terminal tab the same Code shows only its terminals (`view`);
// elsewhere its terminals stay hidden, so the terminal has one place.

export const codeHost = $state<{
  home: HTMLElement | null;
  node: HTMLElement | null;
  /** The Code's terminal drawer shows. */
  terminalOpen: boolean;
  /** Shows the drawer with a shell, focused; null until the Code is mounted. */
  showTerminal: (() => Promise<void>) | null;
  /** Hides the drawer; its shells keep running. */
  hideTerminal: (() => void) | null;
  /** The whole Code, or only its terminals filling the place (the side's Terminal tab). */
  view: "code" | "terminal";
}>({ home: null, node: null, terminalOpen: false, showTerminal: null, hideTerminal: null, view: "code" });

/** An attachment for the element the Code shows in; it goes back home when the element does. */
export function codeSlot(slot: HTMLElement): (() => void) | undefined {
  const node = codeHost.node;
  if (!node) return;
  slot.append(node);
  return () => {
    if (node.parentElement === slot) codeHost.home?.append(node);
  };
}
