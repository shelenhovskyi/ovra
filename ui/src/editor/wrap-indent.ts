// Wrapped lines go on under their own indentation plus two columns, as in
// VS Code's "indent" wrapping: a long call wraps under its arguments, not at
// the left edge. Each line gets `--hang` (its indentation in columns, tabs
// counted to their stop); the CSS pulls the first row back by as much as the
// rest is pushed in. Shared by the editor (a CodeMirror line decoration)
// and the read-only views (`hangOf`, a style on each row).

import { type Extension, RangeSetBuilder } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, ViewPlugin, type ViewUpdate } from "@codemirror/view";

/** Columns of `line`'s leading spaces and tabs, a tab going on to the next stop of `tabSize`. */
export function indentColumns(line: string, tabSize: number): number {
  let columns = 0;
  for (const char of line) {
    if (char === " ") columns++;
    else if (char === "\t") columns += tabSize - (columns % tabSize);
    else break;
  }
  return columns;
}

/**
 * How many UTF-16 units of `line` must stay on its first row: its leading
 * spaces and tabs and the code point after them, 0 for a line without
 * indentation. Browsers may break right after preserved spaces, so a long
 * first word would leave the first row blank and start under the hang.
 */
export function leadOf(line: string): number {
  let end = 0;
  while (line[end] === " " || line[end] === "\t") end++;
  if (end === 0 || end === line.length) return 0;
  const point = line.codePointAt(end) ?? 0;
  return end + (point > 0xffff ? 2 : 1);
}

/** Past this, a line's wrapped rows keep this much indentation, so a deeply indented line still has room. */
const MAX_HANG = 40;

/** The CSS length wrapped rows of `line` move in by: its indentation and two more columns. */
export function hangOf(line: string, tabSize: number): string {
  return `${Math.min(indentColumns(line, tabSize), MAX_HANG) + 2}ch`;
}

/** Keeps a line's indentation and first character on one row (`leadOf`). */
const lead = Decoration.mark({ class: "cm-lead" });

const decorations = new Map<string, Decoration>();
function decoration(hang: string): Decoration {
  let found = decorations.get(hang);
  if (!found) {
    found = Decoration.line({ attributes: { style: `--hang: ${hang}` }, class: "cm-hang" });
    decorations.set(hang, found);
  }
  return found;
}

function build(view: EditorView): DecorationSet {
  const builder = new RangeSetBuilder<Decoration>();
  const { doc, tabSize } = view.state;
  for (const { from, to } of view.visibleRanges) {
    for (let pos = from; pos <= to; ) {
      const line = doc.lineAt(pos);
      builder.add(line.from, line.from, decoration(hangOf(line.text, tabSize)));
      const keep = leadOf(line.text);
      if (keep) builder.add(line.from, line.from + keep, lead);
      pos = line.to + 1;
    }
  }
  return builder.finish();
}

const hangs = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = build(view);
    }
    update(update: ViewUpdate): void {
      if (update.docChanged || update.viewportChanged || update.startState.tabSize !== update.state.tabSize)
        this.decorations = build(update.view);
    }
  },
  { decorations: (plugin) => plugin.decorations },
);

/** CodeMirror's own line padding is 6 px on the left; the hang goes on top of it. */
const hangTheme = EditorView.baseTheme({
  ".cm-lineWrapping .cm-hang": {
    paddingLeft: "calc(6px + var(--hang))",
    textIndent: "calc(-1 * var(--hang))",
  },
  ".cm-lineWrapping .cm-lead": { whiteSpace: "pre" },
});

/** Line wrapping with wrapped rows under the line's indentation. */
export function wrapLines(): Extension {
  return [EditorView.lineWrapping, hangs, hangTheme];
}
