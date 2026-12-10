import { EditorState, Text } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, expect, test } from "vitest";
import type { FoundTest } from "../highlight/protocol";
import { setTestMarks, type TestMarks, testMarksExtension } from "./marks";
import type { Target } from "./runner";

const DOC = Text.of(["mod tests {", "    #[test]", "    fn a() {}", "    #[test]", "    fn b() {}", "}"]);
const a: FoundTest = { name: "a", scopes: ["tests"], line: 3 };
const b: FoundTest = { name: "b", scopes: ["tests"], line: 5 };
const failed = { mark: "failed" as const, title: "cargo test", output: "boom", fixed: false };

let view: EditorView | null = null;
afterEach(() => {
  view?.destroy();
  view = null;
});

test("a run mark per test and one for the file; a failed test offers Fix; a press runs or fixes", () => {
  const ran: Target[] = [];
  const fixed: FoundTest[] = [];
  const marks: TestMarks = {
    tests: [
      { test: a, result: { ...failed, mark: "passed", output: "" } },
      { test: b, result: failed },
    ],
    file: undefined,
    run: (target) => ran.push(target),
    fix: (test) => fixed.push(test),
  };
  view = new EditorView({ state: EditorState.create({ doc: DOC, extensions: testMarksExtension() }) });
  document.body.append(view.dom);
  view.dispatch({ effects: setTestMarks.of(marks) });
  const buttons = [...view.dom.querySelectorAll<HTMLButtonElement>(".cm-test-run")];
  expect(buttons.map((button) => button.title)).toEqual([
    "Run the tests in this file",
    "Run tests > a (passed)",
    "Run tests > b (failed)",
  ]);
  buttons[0]?.click();
  buttons[2]?.click();
  expect(ran).toEqual([{ file: true, tests: [a, b] }, { test: b }]);
  const fix = view.dom.querySelectorAll<HTMLButtonElement>(".cm-test-fix");
  expect(fix).toHaveLength(1);
  fix[0]?.click();
  expect(fixed).toEqual([b]);
  view.dispatch({ effects: setTestMarks.of(null) });
  expect(view.dom.querySelectorAll(".cm-test-run, .cm-test-fix")).toHaveLength(0);
});
