// "Written by task: <title>" with Open, while the mouse is on the line number
// of a line a task's Keep committed (the commit's `Ovra-Task` trailer, in
// `git.blame`). Only on hover: no standing marks. The tip stays while the
// mouse moves from the number towards it, so Open can be pressed.

import { type Extension, StateEffect, StateField } from "@codemirror/state";
import { type BlockInfo, EditorView, lineNumbers, showTooltip, type Tooltip } from "@codemirror/view";
import { lineTask } from "./blame";
import { commitsOf, toDisk } from "./blame-view";
import type { GitHost } from "./extension";
import type { TaskOf } from "./task-of";

type Tip = { line: number; pos: number; title: string; open: () => void };

const setTip = StateEffect.define<Tip | null>();

const tipField = StateField.define<Tip | null>({
  create: () => null,
  update(value, tr) {
    for (const effect of tr.effects) if (effect.is(setTip)) return effect.value;
    return tr.docChanged ? null : value;
  },
  provide: (field) => showTooltip.from(field, (tip) => (tip ? tooltip(tip) : null)),
});

function tooltip(tip: Tip): Tooltip {
  return {
    pos: tip.pos,
    above: false,
    create(view) {
      const dom = document.createElement("div");
      dom.className = "cm-task-tip";
      dom.dataset.testid = "task-tip";
      const text = document.createElement("span");
      text.textContent = `Written by task: ${tip.title}`;
      const open = document.createElement("button");
      open.type = "button";
      open.className = "btn sm";
      open.textContent = "Open";
      open.onclick = () => {
        clear(view);
        tip.open();
      };
      dom.onmouseleave = (event) => {
        if (!inside(view.dom, event.relatedTarget)) clear(view);
      };
      dom.append(text, open);
      return { dom };
    },
  };
}

function inside(dom: HTMLElement, target: EventTarget | null): boolean {
  return target instanceof Node && dom.contains(target);
}

/** The line number last hovered in each view, so moving along one line asks nothing again. */
const hovered = new WeakMap<EditorView, number>();

function clear(view: EditorView): void {
  hovered.delete(view);
  if (view.state.field(tipField, false)) view.dispatch({ effects: setTip.of(null) });
}

async function hover(view: EditorView, host: GitHost, taskOf: TaskOf, block: BlockInfo): Promise<void> {
  const line = view.state.doc.lineAt(block.from).number;
  if (hovered.get(view) === line) return;
  hovered.set(view, line);
  const blame = await host.file.blame();
  if (hovered.get(view) !== line || !blame) return;
  const map = toDisk(view.state, host.saved(), host.dirty());
  const found = map && lineTask(blame, commitsOf(blame), map(line - 1));
  const task = found ? taskOf(found.session, found.time) : null;
  if (!task && !view.state.field(tipField)) return;
  const tip = task && { line, pos: view.state.doc.line(line).from, ...task };
  view.dispatch({ effects: setTip.of(tip) });
}

/** Whether the mouse at (`x`, `y`) left the way between the hovered line and its tip. */
function leftTheWay(view: EditorView, tip: Tip, x: number, y: number): boolean {
  const dom = view.dom.querySelector(".cm-task-tip");
  const line = view.coordsAtPos(tip.pos);
  if (!dom || !line) return true;
  const box = dom.getBoundingClientRect();
  const top = Math.min(line.top, box.top);
  const bottom = Math.max(line.bottom, box.bottom);
  return x > box.right || y < top || y > bottom;
}

const styles = EditorView.baseTheme({
  ".cm-task-tip": { display: "flex", alignItems: "center", gap: "8px", padding: "4px 8px" },
});

/** The tip of the buffer `host`, when it can say which task wrote a line (`taskOf`). */
export function taskTip(host: GitHost): Extension {
  const taskOf = host.taskOf;
  if (!taskOf) return [];
  return [
    tipField,
    lineNumbers({
      domEventHandlers: {
        mousemove: (view, block) => {
          void hover(view, host, taskOf, block);
          return false;
        },
        mouseleave: (view, _block, event) => {
          if (!inside(view.dom, (event as MouseEvent).relatedTarget)) clear(view);
          return false;
        },
      },
    }),
    EditorView.domEventHandlers({
      mousemove: (event, view) => {
        const tip = view.state.field(tipField);
        if (tip && leftTheWay(view, tip, event.clientX, event.clientY)) clear(view);
        return false;
      },
    }),
    styles,
  ];
}
