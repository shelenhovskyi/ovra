import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { expect, test } from "vitest";
import { hangOf, indentColumns, leadOf } from "./wrap-hang";
import { wrapLines } from "./wrap-indent";

test("indentation counts spaces, and tabs to their next stop", () => {
  expect([
    indentColumns("code", 4),
    indentColumns("    x", 4),
    indentColumns("\tx", 4),
    indentColumns("  \tx", 4),
  ]).toEqual([0, 4, 4, 4]);
  expect(indentColumns(" \t \tx", 2)).toEqual(4);
});

test("wrapped rows go two columns past the indentation, at most 42", () => {
  expect([hangOf("x", 4), hangOf("        x", 4), hangOf(`${" ".repeat(90)}x`, 4)]).toEqual(["2ch", "10ch", "42ch"]);
});

test("the editor marks each line with its hang while wrapping", () => {
  const view = new EditorView({
    state: EditorState.create({ doc: "fn a() {\n    call(a, b);\n}", extensions: wrapLines() }),
    parent: document.body,
  });
  const hangs = [...view.contentDOM.querySelectorAll<HTMLElement>(".cm-hang")].map((line) =>
    line.style.getPropertyValue("--hang"),
  );
  expect([view.contentDOM.classList.contains("cm-lineWrapping"), hangs]).toEqual([true, ["2ch", "6ch", "2ch"]]);
  view.destroy();
});

test("an indented line keeps its indentation and first character together", () => {
  expect([leadOf("x"), leadOf("    x = 1"), leadOf("\t#expect"), leadOf("    "), leadOf("  \u{1F600}")]).toEqual([
    0, 5, 2, 0, 4,
  ]);
});

test("the editor keeps each indented line's lead on its first row", () => {
  const view = new EditorView({
    state: EditorState.create({ doc: "fn a() {\n    call(a, b);\n}", extensions: wrapLines() }),
    parent: document.body,
  });
  const leads = [...view.contentDOM.querySelectorAll(".cm-lead")].map((lead) => lead.textContent);
  expect(leads).toEqual(["    c"]);
  view.destroy();
});
