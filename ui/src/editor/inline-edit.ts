// Edit the selection with an agent (docs/specs/inline-edit.md): Mod+I opens
// a one-line box above the selected lines; Enter asks the agent for their
// new text (`agents.edit`), which replaces them in the buffer as one edit.
// Each changed part then gets the line agent-parts.ts draws: what changed,
// Keep and Undo, its new lines tinted and its old lines shown under the
// line. Keep and typing inside a part keep it; Undo puts its old lines back
// with the git gutter's own revert. The file is saved as any edit is.

import { type EditorState, type Extension, Facet, StateEffect, StateField, type Text } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, keymap, WidgetType } from "@codemirror/view";
import { isApple } from "../keys/shortcut";
import type { ContextWarning } from "../lib/protocol";
import { changeText, partButton } from "./agent-parts";
import { revertChange } from "./git/extension";
import { diffLines, type LineHunk } from "./git/linediff";

/** What the editor asks of the core; the host adds the project and the path. */
export type EditAsk = { text: string; from_line: number; to_line: number; ask: string; confirmed: boolean };
export type EditAnswer = { edited: string } | { warning: ContextWarning };
/** Sends an edit; throws with a message for the person when it fails. */
export type EditHost = (ask: EditAsk) => Promise<EditAnswer>;

const editHost = Facet.define<EditHost, EditHost | null>({ combine: (values) => values[0] ?? null });

type Status = "typing" | "working" | "failed" | "include";
/** The box: lines `from` (a line's start) to `to` (a line's end) and what it says. */
type Box = { id: number; from: number; to: number; status: Status; ask: string; message: string };
/**
 * One changed part: its new lines are `from` (a line's start) to `to` (a
 * line's end); a part that only removed lines has none, and `from` is where
 * they were (`end`: after the last line). `old` are the lines it replaced.
 */
type Part = { key: number; from: number; to: number; added: number; old: string[]; end: boolean };
type Edits = { box: Box | null; parts: Part[]; decorations: DecorationSet };

const setBox = StateEffect.define<Box | null>();
const setParts = StateEffect.define<Part[]>();
const dropPart = StateEffect.define<number>();

let made = 0;
let nextPart = 0;

// Block widgets change the layout, so the decorations live in the state, not in a view plugin.
const editsField = StateField.define<Edits>({
  create: () => ({ box: null, parts: [], decorations: Decoration.none }),
  update(value, tr) {
    let { box, parts } = value;
    if (tr.docChanged) {
      const changes = tr.changes;
      // Typing inside a part keeps it as it is now.
      parts = parts
        .filter((p) => !changes.touchesRange(p.from, p.to))
        .map((p) => ({ ...p, from: changes.mapPos(p.from, -1), to: changes.mapPos(p.to, 1) }));
      if (box) box = { ...box, from: changes.mapPos(box.from, -1), to: changes.mapPos(box.to, 1) };
    }
    for (const effect of tr.effects) {
      if (effect.is(setBox)) box = effect.value;
      else if (effect.is(setParts)) parts = effect.value;
      else if (effect.is(dropPart)) parts = parts.filter((p) => p.key !== effect.value);
    }
    if (box === value.box && parts === value.parts) return value;
    return { box, parts, decorations: build(box, parts, tr.state.doc) };
  },
  provide: (field) => EditorView.decorations.from(field, (edits) => edits.decorations),
});

/** The lines of the main selection, or the cursor's line: from a line's start to a line's end. */
function selectedLines(state: EditorState): { from: number; to: number } {
  const { from, to } = state.selection.main;
  const doc = state.doc;
  // A selection that ends where a line starts does not take that line.
  const last = to > from && doc.lineAt(to).from === to ? doc.lineAt(to - 1) : doc.lineAt(to);
  return { from: doc.lineAt(from).from, to: last.to };
}

/** Opens the box above the selected lines (Mod+I); false where the buffer cannot ask. */
export function openEditBox(view: EditorView): boolean {
  if (!view.state.facet(editHost)) return false;
  const lines = selectedLines(view.state);
  made += 1;
  view.dispatch({ effects: setBox.of({ id: made, ...lines, status: "typing", ask: "", message: "" }) });
  return true;
}

function closeBox(view: EditorView): void {
  if (view.state.field(editsField).box) view.dispatch({ effects: setBox.of(null) });
  view.focus();
}

const WARNINGS: Record<ContextWarning, string> = {
  protected: "This file is agent configuration.",
  secret_file: "This file may hold secrets.",
  secret_text: "These lines may hold a secret.",
};

/** Sends the box's request; the answer replaces the lines unless the box closed or moved on. */
async function send(view: EditorView, ask: string, confirmed: boolean): Promise<void> {
  const box = view.state.field(editsField).box;
  const host = view.state.facet(editHost);
  if (!box || !host || !ask.trim()) return;
  const doc = view.state.doc;
  const first = doc.lineAt(box.from);
  const last = doc.lineAt(box.to);
  const original = doc.sliceString(first.from, last.to);
  const working: Box = { ...box, from: first.from, to: last.to, status: "working", ask, message: "" };
  view.dispatch({ effects: setBox.of(working) });
  let answer: EditAnswer;
  try {
    answer = await host({ text: doc.toString(), from_line: first.number, to_line: last.number, ask, confirmed });
  } catch (err) {
    return settle(view, working, { status: "failed", message: err instanceof Error ? err.message : String(err) });
  }
  if ("warning" in answer) return settle(view, working, { status: "include", message: WARNINGS[answer.warning] });
  const now = view.state.field(editsField).box;
  if (now?.id !== working.id) return;
  if (view.state.doc.sliceString(now.from, now.to) !== original) {
    return settle(view, working, { status: "failed", message: "The lines changed meanwhile. Enter tries again." });
  }
  const hunks = diffLines(original.split("\n"), answer.edited.split("\n"));
  if (hunks.length === 0) return settle(view, working, { status: "failed", message: "Claude changed nothing." });
  apply(view, now, original, answer.edited, hunks);
}

/** Shows how the request ended, if the box is still the one that sent it. */
function settle(view: EditorView, sent: Box, how: Pick<Box, "status" | "message">): void {
  const now = view.state.field(editsField).box;
  if (now?.id === sent.id) view.dispatch({ effects: setBox.of({ ...now, ...how }) });
}

/** Replaces the box's lines with `text` as one edit and marks its parts. */
function apply(view: EditorView, box: Box, original: string, text: string, hunks: LineHunk[]): void {
  const firstLine = view.state.doc.lineAt(box.from).number;
  const oldLines = original.split("\n");
  view.dispatch({
    changes: { from: box.from, to: box.to, insert: text },
    effects: setBox.of(null),
    userEvent: "input.agent",
  });
  const doc = view.state.doc;
  const parts = hunks.map((h): Part => {
    const line = firstLine + h.newStart;
    const old = oldLines.slice(h.oldStart, h.oldStart + h.oldCount);
    nextPart += 1;
    const key = nextPart;
    if (h.newCount > 0) {
      return {
        key,
        from: doc.line(line).from,
        to: doc.line(line + h.newCount - 1).to,
        added: h.newCount,
        old,
        end: false,
      };
    }
    const end = line > doc.lines;
    const at = end ? doc.length : doc.line(line).from;
    return { key, from: at, to: at, added: 0, old, end };
  });
  view.dispatch({
    effects: [setParts.of([...view.state.field(editsField).parts, ...parts]), EditorView.announce.of(summary(parts))],
  });
  view.focus();
}

function summary(parts: readonly Part[]): string {
  const added = parts.reduce((n, p) => n + p.added, 0);
  const removed = parts.reduce((n, p) => n + p.old.length, 0);
  const each = parts.length === 1 ? "Keep or Undo it" : `${parts.length} parts, Keep or Undo each`;
  return `${changeText(added, removed)}. ${each}.`;
}

function keep(view: EditorView, key: number): void {
  view.dispatch({ effects: [dropPart.of(key), EditorView.announce.of("Kept.")] });
  view.focus();
}

function undo(view: EditorView, key: number): void {
  const part = view.state.field(editsField).parts.find((p) => p.key === key);
  if (!part) return;
  const doc = view.state.doc;
  const hunk: LineHunk =
    part.added > 0
      ? {
          oldStart: 0,
          oldCount: part.old.length,
          newStart: doc.lineAt(part.from).number - 1,
          newCount: doc.lineAt(part.to).number - doc.lineAt(part.from).number + 1,
        }
      : {
          oldStart: 0,
          oldCount: part.old.length,
          newStart: part.end ? doc.lines : doc.lineAt(part.from).number - 1,
          newCount: 0,
        };
  view.dispatch({
    changes: revertChange(doc, hunk, part.old),
    effects: [dropPart.of(key), EditorView.announce.of("Undone.")],
    userEvent: "input.revert",
  });
  view.focus();
}

class AskBox extends WidgetType {
  constructor(private readonly box: Box) {
    super();
  }

  override eq(other: AskBox): boolean {
    const [a, b] = [this.box, other.box];
    return a.id === b.id && a.status === b.status && a.message === b.message && a.from === b.from && a.to === b.to;
  }

  toDOM(view: EditorView): HTMLElement {
    const { box } = this;
    const dom = element("div", "cm-inline-ask");
    dom.setAttribute("role", "group");
    dom.dataset.testid = "inline-edit";
    const doc = view.state.doc;
    const [first, last] = [doc.lineAt(box.from).number, doc.lineAt(box.to).number];
    const lines = first === last ? `line ${first}` : `lines ${first} to ${last}`;
    dom.setAttribute("aria-label", `Edit ${lines} with Claude`);
    const input = document.createElement("input");
    input.type = "text";
    input.value = box.ask;
    input.placeholder = "What to change";
    input.title = "Enter sends, Escape closes";
    input.setAttribute("aria-label", `What to change in ${lines}`);
    input.readOnly = box.status === "working";
    const status = element("span", "cm-inline-status");
    status.setAttribute("role", "status");
    status.textContent = box.status === "working" ? "Working…" : box.message;
    dom.append(input, status);
    if (box.status === "include") {
      dom.append(partButton("Send anyway", "Send anyway", () => void send(view, input.value, true)));
    }
    input.onkeydown = (event) => {
      if (event.isComposing) return;
      if (event.code === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        closeBox(view);
      } else if ((event.code === "Enter" || event.code === "NumpadEnter") && box.status !== "working") {
        event.preventDefault();
        void send(view, input.value, false);
      }
    };
    requestAnimationFrame(() => {
      if (input.isConnected) input.focus();
    });
    return dom;
  }

  override ignoreEvent(): boolean {
    return true;
  }
}

class PartLine extends WidgetType {
  constructor(private readonly part: Part) {
    super();
  }

  override eq(other: PartLine): boolean {
    return other.part.key === this.part.key;
  }

  toDOM(view: EditorView): HTMLElement {
    const { part } = this;
    const dom = element("div", "cm-agent-part cm-inline-part");
    dom.dataset.testid = "inline-part";
    dom.setAttribute("role", "group");
    const text = changeText(part.added, part.old.length);
    dom.setAttribute("aria-label", text);
    const row = element("div", "cm-inline-row");
    const label = element("span", "");
    label.textContent = text;
    row.append(
      label,
      partButton("Keep", `Keep this part: ${text}`, () => keep(view, part.key)),
      partButton("Undo", `Undo this part: ${text}`, () => undo(view, part.key)),
    );
    dom.append(row);
    if (part.old.length > 0) {
      const old = element("pre", "cm-inline-old");
      old.textContent = part.old.join("\n");
      old.setAttribute("aria-label", "Before");
      dom.append(old);
    }
    return dom;
  }

  override ignoreEvent(): boolean {
    return true;
  }
}

function element(tag: string, className: string): HTMLElement {
  const dom = document.createElement(tag);
  if (className) dom.className = className;
  return dom;
}

const addedLine = Decoration.line({ class: "cm-agent-added" });

function build(box: Box | null, parts: readonly Part[], doc: Text): DecorationSet {
  const ranges = [];
  if (box) ranges.push(Decoration.widget({ widget: new AskBox(box), block: true, side: -1 }).range(box.from));
  for (const part of parts) {
    const at = part.end ? doc.length : doc.lineAt(part.from).from;
    ranges.push(Decoration.widget({ widget: new PartLine(part), block: true, side: part.end ? 1 : -1 }).range(at));
    if (part.added === 0) continue;
    for (let n = doc.lineAt(part.from).number; n <= doc.lineAt(part.to).number; n++) {
      ranges.push(addedLine.range(doc.line(n).from));
    }
  }
  return Decoration.set(ranges, true);
}

const styles = EditorView.baseTheme({
  ".cm-inline-ask": {
    display: "flex",
    alignItems: "center",
    gap: "var(--sp-2)",
    padding: "var(--sp-1) var(--sp-2) var(--sp-1) 0",
    font: "var(--t-small)",
  },
  ".cm-inline-ask input": { flex: "1", minWidth: "0", font: "inherit" },
  ".cm-inline-status": { color: "var(--text-2)", font: "var(--t-caption)" },
  ".cm-inline-part": { display: "block" },
  ".cm-inline-row": { display: "flex", alignItems: "center", gap: "4px" },
  ".cm-inline-row span": { flex: "1" },
  ".cm-inline-old": {
    margin: "0",
    padding: "0 0 2px",
    color: "var(--danger)",
    textDecoration: "line-through",
    font: "inherit",
    fontFamily: "var(--mono)",
    whiteSpace: "pre-wrap",
  },
});

/** Mod+I by the physical key, so it works on any layout. */
function isModI(event: KeyboardEvent): boolean {
  const apple = isApple();
  return (
    event.code === "KeyI" &&
    event.metaKey === apple &&
    event.ctrlKey === !apple &&
    !event.altKey &&
    !event.shiftKey &&
    !event.isComposing
  );
}

/**
 * Editing the selection with an agent in one buffer; `host` sends the
 * edits. Mod+I opens the box.
 */
export function inlineEditExtension(host: EditHost): Extension {
  return [
    editHost.of(host),
    editsField,
    keymap.of([{ any: (view, event) => isModI(event) && openEditBox(view) }]),
    styles,
  ];
}

/** The box and parts, for tests. */
export function inlineEdits(state: EditorState): { box: Box | null; parts: Part[] } {
  const { box, parts } = state.field(editsField);
  return { box, parts };
}
