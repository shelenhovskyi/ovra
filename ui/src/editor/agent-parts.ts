// The parts of a file that an agent In this folder changed, in the editor
// (docs/specs/task-view.md): its added lines are tinted, and a line above
// each part says what it did with Keep and Undo. Keep is the person's mark
// (it folds the part, as in Reviews); Undo throws the part away through the
// review (`review.discard_hunk`), which the core refuses for a stale part.
// The parts come from the review's diff of the file on disk, so they show
// only while the buffer holds exactly that text: any edit hides them until
// the file is saved and the diff is read again.

import { type Extension, StateEffect, StateField, type Text } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, WidgetType } from "@codemirror/view";
import type { ParsedHunk } from "../inbox/hunks";

/** One part to show: where it is in the file and what it did. */
export type AgentPart = {
  key: string;
  /** The line (from 1) the part's line goes above: its first added line, or where removed lines were. */
  line: number;
  /** The lines it added, from 1. */
  added: number[];
  removed: number;
};

type PartActions = { keep: (key: string) => void; undo: (key: string) => void };

/**
 * The parts of `hunks` not marked kept whose added lines are the lines of
 * `doc` where the diff says; a part that does not match is left out.
 */
export function agentParts(hunks: readonly ParsedHunk[], kept: ReadonlySet<string>, doc: Text): AgentPart[] {
  const parts: AgentPart[] = [];
  for (const { key, lines } of hunks) {
    if (kept.has(key)) continue;
    let line: number | null = null;
    const added: number[] = [];
    let removed = 0;
    let matches = true;
    let next = 1;
    for (const l of lines) {
      if (l.kind === "context") next = l.new + 1;
      else if (l.kind === "added") {
        line ??= l.new;
        added.push(l.new);
        next = l.new + 1;
        if (l.new > doc.lines || doc.line(l.new).text !== l.text) matches = false;
      } else if (l.kind === "removed") {
        line ??= next;
        removed++;
      }
    }
    if (line === null || !matches) continue;
    parts.push({ key, line: Math.min(line, doc.lines), added, removed });
  }
  return parts;
}

/** What the part did, in a few words. */
export function partText(part: AgentPart): string {
  return changeText(part.added.length, part.removed);
}

/** "Claude: 2 lines added, 1 line removed". */
export function changeText(added: number, removed: number): string {
  const n = (count: number, what: string) => `${count} ${count === 1 ? "line" : "lines"} ${what}`;
  const said = [added > 0 ? n(added, "added") : "", removed > 0 ? n(removed, "removed") : ""];
  return `Claude: ${said.filter(Boolean).join(", ")}`;
}

type Shown = { parts: AgentPart[]; actions: PartActions | null };

/** Shows `parts` (none: hides them); the actions answer their buttons. */
export const setAgentParts = StateEffect.define<Shown>();

// Block widgets change the layout, so the decorations live in the state, not in a view plugin.
const partsField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(value, tr) {
    for (const effect of tr.effects) if (effect.is(setAgentParts)) return decorations(effect.value, tr.state.doc);
    // The diff's lines are the file on disk: an edit makes them unknown.
    return tr.docChanged ? Decoration.none : value;
  },
  provide: (field) => EditorView.decorations.from(field),
});

class PartLine extends WidgetType {
  constructor(
    private readonly part: AgentPart,
    private readonly actions: PartActions,
  ) {
    super();
  }

  override eq(other: PartLine): boolean {
    return other.part.key === this.part.key && other.part.line === this.part.line && other.actions === this.actions;
  }

  toDOM(): HTMLElement {
    const dom = document.createElement("div");
    dom.className = "cm-agent-part";
    dom.dataset.testid = "agent-part";
    dom.setAttribute("role", "group");
    const text = partText(this.part);
    dom.setAttribute("aria-label", text);
    const label = document.createElement("span");
    label.textContent = text;
    const keep = partButton("Keep", `Keep this part: ${text}`, () => this.actions.keep(this.part.key));
    const undo = partButton("Undo", `Undo this part: ${text}`, () => this.actions.undo(this.part.key));
    dom.append(label, keep, undo);
    return dom;
  }

  override ignoreEvent(): boolean {
    return true;
  }
}

/** A small quiet button of the part's line; a press leaves the text's selection alone. */
export function partButton(text: string, label: string, run: () => void): HTMLButtonElement {
  const dom = document.createElement("button");
  dom.type = "button";
  // The app's own small quiet button (kit/buttons.css).
  dom.className = "btn quiet sm";
  dom.textContent = text;
  dom.setAttribute("aria-label", label);
  // The text keeps its selection: a press is not a click in the text.
  dom.onmousedown = (event) => event.preventDefault();
  dom.onclick = run;
  return dom;
}

const addedLine = Decoration.line({ class: "cm-agent-added" });

function decorations({ parts, actions }: Shown, doc: Text): DecorationSet {
  if (!actions) return Decoration.none;
  const ranges = [];
  for (const part of parts) {
    const at = doc.line(part.line).from;
    ranges.push(Decoration.widget({ widget: new PartLine(part, actions), block: true, side: -1 }).range(at));
    for (const n of part.added) {
      if (n <= doc.lines && n >= part.line) {
        ranges.push(addedLine.range(doc.line(n).from));
      }
    }
  }
  return Decoration.set(ranges, true);
}

const styles = EditorView.baseTheme({
  ".cm-agent-added": { backgroundColor: "color-mix(in srgb, var(--ok) 12%, transparent)" },
  ".cm-agent-part": {
    display: "flex",
    alignItems: "center",
    gap: "4px",
    padding: "2px 8px 2px 0",
    color: "var(--text-2)",
    font: "var(--t-caption)",
  },
  ".cm-agent-part span": { flex: "1" },
  "@media (forced-colors: active)": {
    ".cm-agent-added": { borderLeft: "2px solid CanvasText", backgroundColor: "transparent" },
  },
});

/** The agent's parts of one buffer; `setAgentParts` fills them. */
export function agentPartsExtension(): Extension {
  return [partsField, styles];
}
