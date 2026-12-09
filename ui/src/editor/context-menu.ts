// The file's path in a menu, shared by the editor, the viewer, the tabs and
// other panels. The editor's own menu is in editor-menu.ts, with CodeMirror.

import { commandItem, type MenuEntry } from "../menu/context-menu.svelte";

/** `path` under the project's `root`, written the way the root is (backslashes on Windows). */
export function absolutePath(root: string, path: string): string {
  const windows = root.includes("\\") && !root.includes("/");
  const separator = windows ? "\\" : "/";
  const base = root.endsWith(separator) ? root.slice(0, -1) : root;
  return `${base}${separator}${windows ? path.replaceAll("/", "\\") : path}`;
}

export function clipboard(): Clipboard | null {
  return typeof navigator !== "undefined" && navigator.clipboard ? navigator.clipboard : null;
}

/**
 * Copy path, Copy relative path and Reveal in file tree, shared by the
 * editor, the viewer and the tabs. Reveal shows the open file; `show`, if
 * given, opens `path` first.
 */
export function pathEntries(root: string | null, path: string, show?: () => Promise<void>): MenuEntry[] {
  const board = clipboard();
  const reveal = commandItem("tree.reveal", "Reveal in file tree");
  return [
    board && root !== null && { label: "Copy path", run: () => board.writeText(absolutePath(root, path)) },
    board && { label: "Copy relative path", run: () => board.writeText(path) },
    reveal && show ? { ...reveal, run: () => show().then(reveal.run) } : reveal,
  ];
}
