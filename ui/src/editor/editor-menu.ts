// The editor's context menu: clipboard, search, language features while a
// server serves the file, and the file's path.

import { selectAll } from "@codemirror/commands";
import type { EditorView } from "@codemirror/view";
import { askInThisTask, overTask } from "../code/task-asks.svelte";
import { commandItem, type MenuEntry } from "../menu/context-menu.svelte";
import { askAbout, askedAbout } from "./agent-context";
import { clipboard, pathEntries } from "./context-menu";
import { canRun } from "./lsp/actions";
import { runSearch } from "./search";
import { REPLACE_KEYS } from "./shown-view";

/** The editor's menu; with `canSplit` (one editor group), Split right too. */
export function editorMenu(view: EditorView, root: string | null, path: string, canSplit = false): MenuEntry[] {
  const board = clipboard();
  const { state } = view;
  const selected = () => state.sliceDoc(state.selection.main.from, state.selection.main.to);
  const empty = state.selection.main.empty;
  const search = (action: Parameters<typeof runSearch>[0]) => () => runSearch(action, view);
  return [
    // Items that do not apply are left out (docs/design/components.md).
    board &&
      !empty &&
      !state.readOnly && {
        label: "Cut",
        keys: "Mod+X",
        run: async () => {
          await board.writeText(selected());
          view.dispatch(view.state.replaceSelection(""), { userEvent: "delete.cut", scrollIntoView: true });
        },
      },
    board && !empty && { label: "Copy", keys: "Mod+C", run: () => board.writeText(selected()) },
    // Reading the clipboard needs a browser that allows it; the menu leaves Paste out otherwise.
    typeof board?.readText === "function" &&
      !state.readOnly && {
        label: "Paste",
        keys: "Mod+V",
        run: async () => {
          const text = await board.readText();
          view.dispatch(view.state.replaceSelection(text), { userEvent: "input.paste", scrollIntoView: true });
        },
      },
    { label: "Select all", keys: "Mod+A", run: () => void selectAll(view) },
    "separator",
    // The selection, else the problem at the cursor, else the file.
    { label: "Ask agent", run: () => askAbout(view, path) },
    // In the Code sheet over a task: the same, to that task.
    overTask() && { label: "Ask in this task", run: () => void askInThisTask(askedAbout(view, path)) },
    "separator",
    { label: "Find", keys: "Mod+F", run: search("find") },
    { label: "Replace", keys: REPLACE_KEYS, run: search("replace") },
    { label: "Go to line", keys: "Ctrl+G", run: search("go_to_line") },
    commandItem("editor.go_to_symbol", "Go to symbol"),
    canSplit && commandItem("editor.split_right", "Split right"),
    "separator",
    canRun(view, "quick_fix") && !state.readOnly && commandItem("editor.lsp_quick_fix", "Quick fix…"),
    canRun(view, "definition") && commandItem("editor.lsp_definition", "Go to definition"),
    canRun(view, "references") && commandItem("editor.lsp_references", "Find references"),
    canRun(view, "rename") && !state.readOnly && commandItem("editor.lsp_rename", "Rename symbol"),
    canRun(view, "format") && !state.readOnly && commandItem("editor.lsp_format", "Format file"),
    "separator",
    ...pathEntries(root, path),
  ];
}
