// The tree's context menus (docs/design/components.md): a row's at most 4
// groups and about 15 items, in VS Code's order. Create, open elsewhere and
// find your way first, then copy, then change, Move to Trash last. Every item is also a palette command (`tree.*`)
// or a row key; what a menu leaves out (New file… on a file) stays in the
// palette. Copy copies the files themselves, as Finder does; Copy path and
// Copy relative path copy text, as in VS Code.

import { askInThisTask, overTask } from "../code/task-asks.svelte";
import type { MenuEntry, MenuItem } from "../menu/context-menu.svelte";
import { copyNameItem, ignoreItem, openElsewhereItems, previewItem } from "../menu/file-items";
import { findInFolder } from "../search/find-in";
import { openTerminalIn } from "../terminal/open-in";
import type { FileActions } from "./actions.svelte";
import { addToTask, folderFor } from "./commands";
import { isGone, type Row } from "./model";
import { renameKeys, revealLabel, trashKeys } from "./ops";

/** New file… and New folder… in `dir`. */
function newItems(actions: FileActions, dir: string): MenuItem[] {
  return [
    { label: "New file…", run: () => actions.startNew(dir, "file") },
    { label: "New folder…", run: () => actions.startNew(dir, "dir") },
  ];
}

/** Paste into `dir`, only when something was cut or copied. */
function pasteItem(actions: FileActions, dir: string): MenuItem | null {
  return actions.clip === null ? null : { label: "Paste", keys: "Mod+V", run: () => void actions.paste(dir) };
}

/** Copy path and Copy relative path of `paths`, as text. */
function copyPathItems(actions: FileActions, paths: string[]): MenuItem[] {
  const many = paths.length > 1;
  return [
    { label: many ? "Copy paths" : "Copy path", keys: "Alt+Mod+C", run: () => actions.copyPaths(paths, false) },
    {
      label: many ? "Copy relative paths" : "Copy relative path",
      keys: "Alt+Shift+Mod+C",
      run: () => actions.copyPaths(paths, true),
    },
  ];
}

/**
 * Add to task for the rows at `paths`; `isDir` tells folders from files. In
 * the Code sheet over a task, they are mentioned in that task instead.
 */
export function taskItem(paths: string[], isDir: (path: string) => boolean): MenuItem {
  const rows = paths.map((path) => ({ path, dir: isDir(path) }));
  if (overTask())
    return {
      label: "Mention in this task",
      run: () => {
        for (const { path, dir } of rows) askInThisTask(dir ? { kind: "folder", path } : { kind: "file", path });
      },
    };
  return { label: "Add to task", run: () => addToTask(rows) };
}

/** Opens a terminal in `dir`. */
function terminalItem(dir: string): MenuItem {
  return { label: "Open in terminal", run: () => openTerminalIn(dir) };
}

function trashItem(actions: FileActions, paths: string[]): MenuItem {
  return { label: "Move to Trash", keys: trashKeys(), danger: true, run: () => void actions.trash(paths) };
}

/**
 * The menu of a file or folder row: make and find (folders), open elsewhere,
 * the agent; then copy; then change (git too); Move to Trash last.
 */
export function rowMenu(
  actions: FileActions,
  row: Pick<Row, "path" | "kind"> & Partial<Pick<Row, "git" | "ignored">>,
): MenuEntry[] {
  // A deleted file has only its path left.
  if (isGone({ kind: row.kind, git: row.git ?? null })) return copyPathItems(actions, [row.path]);
  const dir = folderFor(row);
  const folder = row.kind === "dir";
  const files = actions.files;
  return [
    ...(folder ? newItems(actions, dir) : []),
    folder && { label: "Find in folder…", run: () => findInFolder(row.path) },
    !folder && previewItem(row.path),
    ...(folder ? [] : openElsewhereItems(files, row.path)),
    { label: revealLabel(), run: () => actions.reveal(row.path) },
    terminalItem(dir),
    taskItem([row.path], () => folder),
    "separator",
    { label: "Cut", keys: "Mod+X", run: () => actions.cut([row.path]) },
    { label: "Copy", keys: "Mod+C", run: () => actions.copy([row.path]) },
    pasteItem(actions, dir),
    copyNameItem(files, row.path, (text) => actions.copyText(text)),
    ...copyPathItems(actions, [row.path]),
    "separator",
    { label: "Duplicate", keys: "Mod+D", run: () => actions.duplicate(row.path) },
    { label: "Rename…", keys: renameKeys(), run: () => actions.startRename(row.path) },
    !folder && row.git && !row.ignored && { label: "Stage changes", run: () => actions.stage([row.path]) },
    row.git === "untracked" && !row.ignored && ignoreItem(files, row.path, folder),
    "separator",
    trashItem(actions, [row.path]),
  ];
}

/** The menu of several selected rows: what works on all of them at once. */
export function selectionMenu(actions: FileActions, paths: string[], isDir: (path: string) => boolean): MenuEntry[] {
  return [
    taskItem(paths, isDir),
    "separator",
    { label: "Cut", keys: "Mod+X", run: () => actions.cut(paths) },
    { label: "Copy", keys: "Mod+C", run: () => actions.copy(paths) },
    ...copyPathItems(actions, paths),
    "separator",
    trashItem(actions, paths),
  ];
}

/** The menu of the space below the rows and of the header: the project folder. */
export function rootMenu(actions: FileActions, collapseAll: () => void): MenuEntry[] {
  return [
    ...newItems(actions, ""),
    { label: "Reveal project folder", run: () => actions.reveal("") },
    terminalItem(""),
    "separator",
    pasteItem(actions, ""),
    { label: "Collapse all", run: collapseAll },
  ];
}
