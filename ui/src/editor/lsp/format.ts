// Formatting a file: with its language server when that can format, else
// with the first formatter installed for it (`ext.format`, an extension's
// or Ovra's own, docs/specs/extensions.md). Format on save (Settings >
// Editor) does this just before the file is written. Saving never waits
// long and never fails because of the formatter: none, an error or a slow
// answer all save the text as it is.

import { getIndentUnit, indentUnit } from "@codemirror/language";
import { LSPPlugin } from "@codemirror/lsp-client";
import type { ChangeSpec, Text } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import type { ProjectId } from "../../lib/protocol";
import type { Transport } from "../../lib/transport";

/** How long a save waits for formatting before it saves the text unformatted. */
export const FORMAT_ON_SAVE_TIMEOUT_MS = 1000;

type Position = { line: number; character: number };
type TextEdit = { range: { start: Position; end: Position }; newText: string };

/** Formats a file's text with a formatter: the new text, or null when none applies. */
export type Formatter = (text: string) => Promise<string | null>;

/** The formatters installed for `path` in `project`, through the core. */
export function formatterFor(transport: Transport, project: ProjectId, path: string): Formatter {
  return async (text) => (await transport.call({ method: "ext.format", params: { project, path, text } })).data;
}

/** Whether a language server serves `view` and formats files. */
function serverFormats(view: EditorView): boolean {
  const capabilities = LSPPlugin.get(view)?.client.serverCapabilities as Record<string, unknown> | null | undefined;
  return Boolean(capabilities?.documentFormattingProvider);
}

/**
 * One change from `doc` to `text`, only over the part that differs, so the
 * cursor and folds outside it stay; null when nothing differs.
 */
export function changeTo(doc: Text, text: string): ChangeSpec | null {
  const old = doc.toString();
  if (old === text) return null;
  const most = Math.min(old.length, text.length);
  let start = 0;
  while (start < most && old.charCodeAt(start) === text.charCodeAt(start)) start++;
  let end = 0;
  while (end < most - start && old.charCodeAt(old.length - 1 - end) === text.charCodeAt(text.length - 1 - end)) end++;
  return { from: start, to: old.length - end, insert: text.slice(start, text.length - end) };
}

/** Puts a formatter's `text` for `doc` in `view` as one change undo takes back. */
function apply(view: EditorView, doc: Text, text: string): void {
  const change = changeTo(doc, text);
  // An answer to text the person has changed since is not applied.
  if (change && view.state.doc === doc) view.dispatch({ changes: change, userEvent: "format" });
}

/** Formats `view`'s text with `formatter`; false when no formatter applies. */
export async function formatWith(view: EditorView, formatter: Formatter): Promise<boolean> {
  const doc = view.state.doc;
  const text = await formatter(doc.toString());
  if (text !== null) apply(view, doc, text);
  return text !== null;
}

/** Resolves to `work`'s answer, or to null once the save stops waiting. */
async function inTime<T>(work: Promise<T>): Promise<T | null> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<null>((resolve) => {
    timer = setTimeout(() => resolve(null), FORMAT_ON_SAVE_TIMEOUT_MS);
  });
  try {
    return await Promise.race([work, late]);
  } finally {
    clearTimeout(timer);
  }
}

/** Formats `view`'s file before a save, if a server or `formatter` can; resolves once done or given up. */
export async function formatBeforeSave(view: EditorView, formatter: Formatter): Promise<void> {
  const plugin = LSPPlugin.get(view);
  if (!plugin || !serverFormats(view)) {
    const doc = view.state.doc;
    try {
      const text = await inTime(formatter(doc.toString()));
      if (text !== null) apply(view, doc, text);
    } catch (err) {
      console.warn("[format] format on save failed:", err);
    }
    return;
  }
  plugin.client.sync();
  const doc = view.state.doc;
  const request = plugin.client.request<unknown, TextEdit[] | null>("textDocument/formatting", {
    textDocument: { uri: plugin.uri },
    options: {
      tabSize: getIndentUnit(view.state),
      insertSpaces: !view.state.facet(indentUnit).includes("\t"),
    },
  });
  let edits: TextEdit[] | null;
  try {
    edits = await inTime(request);
  } catch (err) {
    console.warn("[lsp] format on save failed:", err);
    return;
  }
  // An answer to text the person has changed since, or to another file, is not applied.
  if (!edits?.length || view.state.doc !== doc || LSPPlugin.get(view) !== plugin) return;
  try {
    const changes: ChangeSpec[] = edits.map((edit) => ({
      from: plugin.fromPosition(edit.range.start, doc),
      to: plugin.fromPosition(edit.range.end, doc),
      insert: edit.newText,
    }));
    view.dispatch({ changes, userEvent: "format" });
  } catch (err) {
    console.warn("[lsp] format on save not applied:", err);
  }
}
