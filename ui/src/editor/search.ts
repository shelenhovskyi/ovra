// Find, replace and go to line in the shown editor: CodeMirror's own panels,
// reachable from the palette and the context menu, not only from its keys.

import { gotoLine, openSearchPanel } from "@codemirror/search";
import { EditorState } from "@codemirror/state";
import type { Command, EditorView } from "@codemirror/view";
import { type SearchAction, shownView } from "./shown-view";

/** The panels' words in sentence case, as the rest of the app writes them (quiet-style.md). */
export const searchPhrases = EditorState.phrases.of({
  next: "Next",
  previous: "Previous",
  all: "All",
  "match case": "Match case",
  regexp: "Regex",
  "by word": "By word",
  replace: "Replace",
  "replace all": "Replace all",
  go: "Go",
  close: "Close",
});

/** CodeMirror's go-to-line field, named for screen readers (its visible label does not name it). */
export const goToLine: Command = (view) => {
  const done = gotoLine(view);
  view.dom.querySelector(".cm-goto-line input")?.setAttribute("aria-label", "Go to line");
  return done;
};

/** Opens the search panel (with the replace field focused for "replace") or the go-to-line field. */
export function runSearch(action: SearchAction, view: EditorView | null = shownView()): void {
  if (!view) return;
  if (action === "go_to_line") {
    goToLine(view);
    return;
  }
  openSearchPanel(view);
  if (action === "replace") {
    const field = view.dom.querySelector<HTMLInputElement>(".cm-search input[name=replace]");
    field?.focus();
    field?.select();
  }
}
