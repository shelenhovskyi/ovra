// The tree's file actions as palette commands. They act on the active row
// (a folder's new file goes inside it, a file's next to it) and have no global
// keys: F2 and Delete belong to the focused tree, the editor has its own F2.

import { askAgent } from "../agents/context.svelte";
import { registerCommand } from "../keys/commands";
import { addToGitignore, openInDefaultApp, openWithApp } from "../menu/file-items";
import { findInFolder } from "../search/find-in";
import { openTerminalIn } from "../terminal/open-in";
import type { FileActions } from "./actions.svelte";
import { isGone, parentOf, type Row } from "./model";
import { revealLabel } from "./ops";

/** The folder a new entry goes in when `row` is active (`""` is the project folder). */
export function folderFor(row: Pick<Row, "path" | "kind"> | null): string {
  if (!row) return "";
  return row.kind === "dir" ? row.path : parentOf(row.path);
}

/** Adds rows to the agent's task box as chips, as dragging them onto it does. */
export function addToTask(rows: { path: string; dir: boolean }[]): void {
  for (const { path, dir } of rows) askAgent(dir ? { kind: "folder", path } : { kind: "file", path });
}

/**
 * Registers the commands; `active` is the active real row, `chosen` the
 * selected rows on disk (or the active one), `show` makes the tree visible first.
 */
export function registerFileCommands(
  actions: FileActions,
  active: () => Pick<Row, "path" | "kind" | "git"> | null,
  chosen: () => string[],
  show: () => void,
  isDir: (path: string) => boolean = () => false,
): () => void {
  const on = (run: (row: Pick<Row, "path" | "kind">) => unknown) => () => {
    const row = active();
    if (!row || isGone(row)) return;
    show();
    void run(row);
  };
  const all = (run: (paths: string[]) => unknown) => () => {
    const paths = chosen();
    if (paths.length === 0) return;
    show();
    void run(paths);
  };
  const create = (entry: "file" | "dir") => () => {
    show();
    void actions.startNew(folderFor(active()), entry);
  };
  const unregister = [
    registerCommand({ id: "tree.new_file", title: "New file…", keywords: ["create", "add"], run: create("file") }),
    registerCommand({ id: "tree.new_folder", title: "New folder…", keywords: ["create", "add"], run: create("dir") }),
    registerCommand({ id: "tree.rename", title: "Rename file…", run: on((row) => actions.startRename(row.path)) }),
    registerCommand({ id: "tree.duplicate", title: "Duplicate file", run: on((row) => actions.duplicate(row.path)) }),
    registerCommand({
      id: "tree.trash",
      title: "Move file to Trash",
      keywords: ["delete", "remove"],
      run: all((paths) => actions.trash(paths)),
    }),
    registerCommand({ id: "tree.cut", title: "Cut files", run: all((paths) => actions.cut(paths)) }),
    registerCommand({ id: "tree.copy", title: "Copy files", run: all((paths) => actions.copy(paths)) }),
    registerCommand({
      id: "tree.paste",
      title: "Paste files",
      run: () => {
        show();
        void actions.paste(folderFor(active()));
      },
    }),
    registerCommand({
      id: "tree.copy_path",
      title: "Copy path of selected file",
      run: all((paths) => actions.copyPaths(paths, false)),
    }),
    registerCommand({
      id: "tree.copy_relative_path",
      title: "Copy relative path of selected file",
      run: all((paths) => actions.copyPaths(paths, true)),
    }),
    registerCommand({
      id: "tree.open_in_terminal",
      title: "Open folder in terminal",
      run: () => openTerminalIn(folderFor(active())),
    }),
    registerCommand({
      id: "tree.find_in_folder",
      title: "Find in folder…",
      run: () => findInFolder(folderFor(active())),
    }),
    registerCommand({
      id: "tree.add_to_task",
      title: "Add selected files to the task",
      category: "Agents",
      keywords: ["context", "agent", "@"],
      run: () => addToTask(chosen().map((path) => ({ path, dir: isDir(path) }))),
    }),
    registerCommand({ id: "tree.undo", title: "Undo file operation", run: () => void actions.undo() }),
    registerCommand({ id: "tree.redo", title: "Redo file operation", run: () => void actions.redo() }),
    registerCommand({
      id: "tree.open_default",
      title: "Open selected file in default app",
      keywords: ["external", "system"],
      run: on((row) => row.kind !== "dir" && openInDefaultApp(actions.files, row.path)),
    }),
    registerCommand({
      id: "tree.open_with",
      title: "Open selected file with…",
      keywords: ["external", "app"],
      run: on((row) => row.kind !== "dir" && openWithApp(actions.files, row.path)),
    }),
    registerCommand({
      id: "tree.copy_name",
      title: "Copy name of selected file",
      run: all((paths) =>
        actions
          .copyText(paths.map((p) => p.slice(p.lastIndexOf("/") + 1)).join("\n"))
          .catch(() => actions.fail(new Error("Could not copy"))),
      ),
    }),
    registerCommand({
      id: "tree.add_to_gitignore",
      title: "Add selected file to .gitignore",
      category: "Git",
      run: on((row) => addToGitignore(actions.files, row.path, row.kind === "dir")),
    }),
    registerCommand({
      id: "tree.stage",
      title: "Stage selected file",
      category: "Git",
      run: all((paths) => actions.stage(paths)),
    }),
    registerCommand({
      id: "tree.reveal_in_os",
      title: revealLabel(),
      run: () => void actions.reveal(active()?.path ?? ""),
    }),
  ];
  return () => {
    for (const off of unregister) off();
  };
}
