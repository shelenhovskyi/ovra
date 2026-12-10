// The run marks of the shown file (docs/specs/editor-tests.md): a ▶ in a
// gutter beside each test and one on line 1 for the whole file, green or
// red once a run ended, dimmed while one runs; a failed test's line ends
// with Fix. Editor.svelte fills them with `setTestMarks`.

import { type Extension, RangeSet, StateEffect, StateField, type Text } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, GutterMarker, gutter, WidgetType } from "@codemirror/view";
import type { FoundTest } from "../highlight/protocol";
import type { Target } from "./runner";
import type { Mark, Result } from "./runs.svelte";

/** The file's tests with their results, the file's own result, and what a press does. */
export type TestMarks = {
  tests: readonly { test: FoundTest; result: Result | undefined }[];
  file: Result | undefined;
  run(target: Target): void;
  fix(test: FoundTest): void;
};

/** Shows `marks` in the shown file; null hides them. */
export const setTestMarks = StateEffect.define<TestMarks | null>();

const WORDS: Record<Mark, string> = { running: "running", passed: "passed", failed: "failed", not_run: "not run" };

class RunMarker extends GutterMarker {
  constructor(
    readonly label: string,
    readonly result: Result | undefined,
    readonly press: () => void,
  ) {
    super();
  }

  override eq(other: RunMarker): boolean {
    return (
      other.label === this.label &&
      other.result?.mark === this.result?.mark &&
      other.result?.output === this.result?.output
    );
  }

  override toDOM(): Node {
    const button = document.createElement("button");
    button.type = "button";
    const mark = this.result?.mark;
    button.className = `cm-test-run${mark ? ` cm-test-${mark}` : ""}`;
    button.textContent = "\u25b6";
    const why = mark === "not_run" ? `: ${this.result?.output}` : "";
    button.title = mark ? `${this.label} (${WORDS[mark]}${why})` : this.label;
    button.setAttribute("aria-label", button.title);
    button.addEventListener("mousedown", (event) => event.preventDefault());
    button.addEventListener("click", () => this.press());
    return button;
  }
}

class FixWidget extends WidgetType {
  constructor(
    readonly name: string,
    readonly press: () => void,
  ) {
    super();
  }

  override eq(other: FixWidget): boolean {
    return other.name === this.name;
  }

  override toDOM(): HTMLElement {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "cm-test-fix";
    button.textContent = "Fix";
    button.title = `Start a task to fix ${this.name}`;
    button.addEventListener("mousedown", (event) => event.preventDefault());
    button.addEventListener("click", () => this.press());
    return button;
  }

  override ignoreEvent(): boolean {
    return true;
  }
}

type Shown = { markers: RangeSet<GutterMarker>; fixes: DecorationSet };

const NONE: Shown = { markers: RangeSet.empty, fixes: Decoration.none };

function nameOf(test: FoundTest): string {
  return [...test.scopes, test.name].join(" > ");
}

/** The markers and Fix buttons of `marks` on `doc`. */
function testDecorations(marks: TestMarks | null, doc: Text): Shown {
  if (!marks || marks.tests.length === 0) return NONE;
  const markers = [
    new RunMarker("Run the tests in this file", marks.file, () =>
      marks.run({ file: true, tests: marks.tests.map((t) => t.test) }),
    ).range(doc.line(1).from),
  ];
  const fixes = [];
  for (const { test, result } of marks.tests) {
    if (test.line < 1 || test.line > doc.lines) continue;
    const line = doc.line(test.line);
    if (test.line > 1)
      markers.push(new RunMarker(`Run ${nameOf(test)}`, result, () => marks.run({ test })).range(line.from));
    if (result?.mark === "failed" && !result.fixed)
      fixes.push(
        Decoration.widget({ widget: new FixWidget(nameOf(test), () => marks.fix(test)), side: 1 }).range(line.to),
      );
  }
  return { markers: RangeSet.of(markers, true), fixes: Decoration.set(fixes, true) };
}

const field = StateField.define<Shown>({
  create: () => NONE,
  update(value, tr) {
    for (const effect of tr.effects) if (effect.is(setTestMarks)) return testDecorations(effect.value, tr.state.doc);
    return tr.docChanged ? { markers: value.markers.map(tr.changes), fixes: value.fixes.map(tr.changes) } : value;
  },
  provide: (f) => EditorView.decorations.from(f, (shown) => shown.fixes),
});

const theme = EditorView.baseTheme({
  ".cm-test-gutter .cm-gutterElement": { display: "flex", alignItems: "center" },
  ".cm-test-run": {
    border: "none",
    background: "none",
    padding: "0 2px",
    cursor: "pointer",
    fontSize: "0.75em",
    color: "var(--text-3)",
  },
  ".cm-test-run:hover": { color: "var(--text)" },
  ".cm-test-running": { opacity: "0.4" },
  ".cm-test-passed": { color: "var(--ok)" },
  ".cm-test-failed": { color: "var(--danger)" },
  ".cm-test-fix": { marginLeft: "1em", font: "inherit", fontSize: "0.85em", cursor: "pointer" },
});

/** The run marks of one buffer; `setTestMarks` fills them. */
export function testMarksExtension(): Extension {
  return [field, gutter({ class: "cm-test-gutter", markers: (view) => view.state.field(field).markers }), theme];
}
