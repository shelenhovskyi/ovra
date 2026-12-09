// What the editor offers an agent task without CodeMirror loaded: Ask agent
// on a row of the Problems list, and the @ menu's source, which asks the
// shown editor (agent-context.ts, part of the loaded editor) for its part.

import { askAgent, registerContextSource } from "../agents/context.svelte";
import { engine } from "./load-engine";
import type { Problem } from "./lsp/problems.svelte";
import { shownView } from "./shown-view";

/** What the core takes of one text item, in UTF-8 bytes. */
const MAX_BYTES = 16 * 1024;

/** The start of `text` that fits in `bytes` of UTF-8. */
export function fitBytes(text: string, bytes = MAX_BYTES): string {
  const encoder = new TextEncoder();
  if (encoder.encode(text).length <= bytes) return text;
  let low = 0;
  let high = text.length;
  while (low < high) {
    const mid = Math.ceil((low + high) / 2);
    if (encoder.encode(text.slice(0, mid)).length <= bytes) low = mid;
    else high = mid - 1;
  }
  return text.slice(0, low);
}

/** Offers the focused editor's selection and problems while the editor is in edit mode. */
export function registerEditorContext(workspace: {
  readonly openPath: string | null;
  readonly mode: string;
}): () => void {
  return registerContextSource("editor", () => {
    const view = shownView();
    const path = workspace.openPath;
    return view && path && workspace.mode === "edit" ? (engine()?.editorSuggestions(view, path) ?? []) : [];
  });
}

/** Ask agent from a row of the Problems list. */
export function askAboutProblem(path: string, item: Problem): void {
  askAgent({
    kind: "problem",
    path,
    line: item.line,
    severity: item.severity,
    message: fitBytes(item.message, 4096),
    source: item.source,
  });
}
