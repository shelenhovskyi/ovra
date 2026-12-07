import { EditorState, Text } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, expect, it } from "vitest";
import { debugDecorations, debugMarksExtension, marksOf, setDebugMarks } from "./debug-marks";

const DOC = Text.of(["def slow():", "    n = 41", "    return n + 1", ""]);
const mark = (file: string, line: number, stopped: boolean) => ({ session: "s1", file, line, stopped });

let view: EditorView | null = null;
afterEach(() => {
  view?.destroy();
  view = null;
});

it("marks the agent's breakpoint lines and the stopped one, once per line, never past the end", () => {
  const marks = [mark("a.py", 2, false), mark("a.py", 2, true), mark("a.py", 3, false), mark("a.py", 99, false)];
  const set = debugDecorations(marks, DOC);
  const found: [number, string][] = [];
  set.between(0, DOC.length, (from, _to, d) => {
    found.push([DOC.lineAt(from).number, String(d.spec.class)]);
  });
  expect(found).toEqual([
    [2, "cm-agent-stopped"],
    [3, "cm-agent-break"],
  ]);
  expect(marksOf([mark("a.py", 1, false), mark("b.py", 1, false)], "b.py")).toHaveLength(1);
});

it("shows and hides the marks in a view", () => {
  view = new EditorView({ state: EditorState.create({ doc: DOC, extensions: debugMarksExtension() }) });
  view.dispatch({ effects: setDebugMarks.of([mark("a.py", 1, false)]) });
  const line = view.dom.querySelector(".cm-agent-break");
  expect(line?.getAttribute("title")).toBe("Agent's breakpoint");
  view.dispatch({ effects: setDebugMarks.of([]) });
  expect(view.dom.querySelector(".cm-agent-break")).toBeNull();
});
