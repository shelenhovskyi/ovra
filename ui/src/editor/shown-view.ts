// Which editor view is shown, for the commands, menus and context sources
// that act on it. Kept apart from CodeMirror's code (search.ts), so the
// window's first script can ask without loading the editor (load-engine.ts).

import type { EditorView } from "@codemirror/view";
import { isApple } from "../keys/shortcut";

/**
 * Replace in file: Ctrl+H as in VS Code, Cmd+Alt+F on Apple keyboards, where
 * Cmd+H hides the app. The editor answers Mod+Alt+F on every keyboard.
 */
export const REPLACE_KEYS = isApple() ? "Mod+Alt+F" : "Mod+H";

export type SearchAction = "find" | "replace" | "go_to_line";

/** The view the editor shows, set by `Editor.svelte`. */
let shown: EditorView | null = null;

export function showView(view: EditorView | null): void {
  shown = view;
}

/** `view` no longer shows a file; another editor may have taken its place already. */
export function hideView(view: EditorView): void {
  if (shown === view) shown = null;
}

/** The view the editor shows, or null. */
export function shownView(): EditorView | null {
  return shown;
}
