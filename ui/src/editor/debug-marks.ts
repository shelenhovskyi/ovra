// The agents' debuggers in the editor (docs/specs/debugger.md): a line with
// an agent's breakpoint carries a dot, the line its program stopped at is
// tinted. The marks come from `debug.marks`, by the file's path in the
// agent's folder, which is the project's path for the same file.

import { type Extension, RangeSetBuilder, StateEffect, StateField, type Text } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView } from "@codemirror/view";
import type { DebugMark } from "../lib/protocol";

/** Shows `marks` of the shown file (none: hides them). */
export const setDebugMarks = StateEffect.define<DebugMark[]>();

const breakpoint = Decoration.line({ class: "cm-agent-break", attributes: { title: "Agent's breakpoint" } });
const stopped = Decoration.line({
  class: "cm-agent-stopped",
  attributes: { title: "The agent's program stopped here" },
});

/** The decorations of `marks` on `doc`: one per line, stopped over breakpoint. */
export function debugDecorations(marks: readonly DebugMark[], doc: Text): DecorationSet {
  const lines = new Map<number, boolean>();
  for (const m of marks) {
    if (m.line < 1 || m.line > doc.lines) continue;
    lines.set(m.line, (lines.get(m.line) ?? false) || m.stopped);
  }
  const builder = new RangeSetBuilder<Decoration>();
  for (const line of [...lines.keys()].sort((a, b) => a - b)) {
    builder.add(doc.line(line).from, doc.line(line).from, lines.get(line) ? stopped : breakpoint);
  }
  return builder.finish();
}

const marksField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(value, tr) {
    for (const effect of tr.effects) if (effect.is(setDebugMarks)) return debugDecorations(effect.value, tr.state.doc);
    return value.map(tr.changes);
  },
  provide: (field) => EditorView.decorations.from(field),
});

const theme = EditorView.baseTheme({
  ".cm-agent-break": { boxShadow: "inset 3px 0 0 var(--accent)" },
  ".cm-agent-stopped": { boxShadow: "inset 3px 0 0 var(--accent)", backgroundColor: "var(--accent-soft)" },
});

/** The agents' debug marks of one buffer; `setDebugMarks` fills them. */
export function debugMarksExtension(): Extension {
  return [marksField, theme];
}

/** The marks of `path` (relative to the project) among the project's. */
export function marksOf(marks: readonly DebugMark[], path: string): DebugMark[] {
  return marks.filter((m) => m.file === path);
}
