// What the person has open, for "Sees what I have open" (docs/specs/sees.md):
// the side's tab, the file the project's Code or a task's Code tab shows,
// the lines on screen, the cursor and the selection. The editor's own state
// gives them for a file in edit mode; a viewer's rows (`data-line`) and the
// page's selection give them otherwise. The page's selection is kept from
// when the person made it: clicking into the message box moves it there.

import type { EditorView } from "@codemirror/view";
import { cut, registerViewSource, sees, type View } from "../agents/sees.svelte";
import { shownView } from "../editor/search";
import type { Workspace } from "../shell/workspace.svelte";
import { codeHost } from "./host.svelte";
import { taskFiles } from "./task-links";

type Picked = { path: string | null; text: string; lines: [number, number] | null };

/** The last selection made in the side outside an editor; null once it was cleared there. */
let picked: Picked | null = null;

function lineOf(node: Node | null): number | null {
  const el = node instanceof Element ? node : node?.parentElement;
  const row = el?.closest<HTMLElement>("[data-line]");
  const n = row ? Number(row.dataset.line) : Number.NaN;
  return Number.isFinite(n) && n > 0 ? n : null;
}

/** Keeps the page's selection inside the side (not in an editor, which keeps its own). */
export function noteSelection(doc: Document, path: () => string | null): void {
  const sel = doc.getSelection();
  if (!sel || sel.rangeCount === 0) return;
  const at = sel.anchorNode instanceof Element ? sel.anchorNode : sel.anchorNode?.parentElement;
  if (!at?.closest('[data-testid="side"]') || at.closest(".cm-editor")) return;
  if (sel.isCollapsed) {
    picked = null;
  } else {
    const text = sel.toString();
    // The first line by where the selection starts, the last by its text: a selection that ends at a line's start does not take it.
    const first = lineOf(sel.getRangeAt(0).startContainer);
    const count = text.replace(/\n$/, "").split("\n").length;
    picked = { path: path(), text, lines: first ? [first, first + count - 1] : null };
  }
  sees.tick += 1;
}

/** The first and last line of `view` on screen. */
export function editorLines(view: EditorView): [number, number] {
  const box = view.scrollDOM.getBoundingClientRect();
  const doc = view.state.doc;
  const top = view.lineBlockAtHeight(Math.max(0, box.top - view.documentTop));
  const bottom = view.lineBlockAtHeight(Math.max(0, box.bottom - view.documentTop - 1));
  return [doc.lineAt(top.from).number, doc.lineAt(Math.min(bottom.from, doc.length)).number];
}

/** The first and last row with a line number on screen inside `root`. */
export function rowLines(root: Element): [number, number] | null {
  const rows = root.querySelectorAll<HTMLElement>("[data-line]");
  if (rows.length === 0) return null;
  const box = root.getBoundingClientRect();
  let first: number | null = null;
  let lastSeen: number | null = null;
  for (const row of rows) {
    const r = row.getBoundingClientRect();
    if (r.bottom <= box.top || r.height === 0) continue;
    if (r.top >= box.bottom) break;
    const n = Number(row.dataset.line);
    first ??= n;
    lastSeen = n;
  }
  return first !== null && lastSeen !== null ? [first, lastSeen] : null;
}

function shows(el: Element | null | undefined): el is HTMLElement {
  return !!el && el.isConnected && el.getClientRects().length > 0;
}

/** The editor's file, lines, cursor and selection. */
function fromEditor(view: EditorView): Pick<View, "lines" | "cursor" | "selected_lines" | "selected"> {
  const doc = view.state.doc;
  const { from, to, head, empty } = view.state.selection.main;
  const out: Pick<View, "lines" | "cursor" | "selected_lines" | "selected"> = {
    lines: editorLines(view),
    cursor: doc.lineAt(head).number,
  };
  if (!empty) {
    const first = doc.lineAt(from).number;
    // A selection that ends where a line starts does not take that line.
    const end = doc.lineAt(to).from === to && to > from ? doc.lineAt(to - 1) : doc.lineAt(to);
    out.selected_lines = [first, end.number];
    out.selected = cut(view.state.sliceDoc(from, to));
  }
  return out;
}

/** Reads what `workspace` shows; registered while the window lives. */
export function registerOpenView(
  workspace: Pick<Workspace, "side" | "selected" | "openPath" | "mode">,
  doc: Document = document,
): () => void {
  /** The side's tab and the file shown; the editor's details come after. */
  const base = (session: string | null): View => {
    const side = workspace.side;
    const task = workspace.selected !== "coordinator" ? (session ?? workspace.selected) : null;
    const scope = task ? side.scope : "project";
    const view: View = { kind: "view" };
    if (side.open) view.tab = side.tab;
    if (side.open && side.tab === "files" && scope === "task" && task) {
      const path = taskFiles.get(task);
      if (path) view.path = path;
    } else if (codeHost.view === "code" && shows(codeHost.node) && workspace.openPath) {
      view.path = workspace.openPath;
    }
    return view;
  };
  const onselection = () => noteSelection(doc, () => base(null).path ?? null);
  let frame = 0;
  const onscroll = () => {
    if (!sees.on || frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      sees.tick += 1;
    });
  };
  doc.addEventListener("selectionchange", onselection);
  doc.addEventListener("scroll", onscroll, { capture: true, passive: true });
  const unregister = registerViewSource((session) => {
    const view = base(session);
    const sideEl = doc.querySelector('[data-testid="side"]');
    const code = codeHost.node;
    if (view.path && view.path === workspace.openPath && shows(code)) {
      const editor = shownView();
      if (workspace.mode === "edit" && editor && code.contains(editor.dom)) {
        Object.assign(view, fromEditor(editor));
        return view;
      }
      const lines = rowLines(code.querySelector(".viewer .content") ?? code);
      if (lines) view.lines = lines;
    }
    if (picked && shows(sideEl) && picked.path === (view.path ?? null)) {
      if (picked.lines) view.selected_lines = picked.lines;
      view.selected = cut(picked.text);
    }
    return view.tab || view.path ? view : null;
  });
  return () => {
    doc.removeEventListener("selectionchange", onselection);
    doc.removeEventListener("scroll", onscroll, { capture: true });
    if (frame) cancelAnimationFrame(frame);
    unregister();
  };
}
