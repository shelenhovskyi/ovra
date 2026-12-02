import { EditorSelection, EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import { type EditAnswer, type EditAsk, inlineEditExtension, inlineEdits, openEditBox } from "./inline-edit";

const DOC = ["fn a() {", "  let x = 1;", "", "  let y = 2;", "}"].join("\n");

let view: EditorView | null = null;
afterEach(() => {
  view?.destroy();
  view = null;
});

/** A view of `doc` with lines `from` to `to` (1-based) selected, whose edits `host` answers. */
function setup(host: (ask: EditAsk) => Promise<EditAnswer>, from = 2, to = 4, doc = DOC): EditorView {
  const state = EditorState.create({ doc, extensions: inlineEditExtension(host) });
  view = new EditorView({ state, parent: document.body });
  const d = view.state.doc;
  view.dispatch({ selection: EditorSelection.range(d.line(from).from + 2, d.line(to).from + 1) });
  return view;
}

const box = () => document.querySelector<HTMLElement>("[data-testid=inline-edit]");
const input = () => box()?.querySelector("input") as HTMLInputElement;
const parts = () => [...document.querySelectorAll<HTMLElement>("[data-testid=inline-part]")];

function press(target: Element, code: string, init: KeyboardEventInit = {}): void {
  target.dispatchEvent(new KeyboardEvent("keydown", { code, key: code, bubbles: true, cancelable: true, ...init }));
}

async function ask(text: string): Promise<void> {
  input().value = text;
  press(input(), "Enter");
  await vi.waitFor(() => expect(box()?.textContent ?? "").not.toContain("Working"));
}

describe("inline edit", () => {
  it("opens on Mod+I by the physical key and sends whole selected lines with the buffer", async () => {
    const host = vi.fn(async (): Promise<EditAnswer> => ({ edited: "  let x = 10;\n\n  let y = 2;" }));
    const v = setup(host);
    // A Ukrainian layout types a Cyrillic letter on the I key.
    press(v.contentDOM, "KeyI", { key: "\u0448", ctrlKey: true });
    expect(box()?.getAttribute("aria-label")).toBe("Edit lines 2 to 4 with Claude");
    await ask(" rename ");
    expect(host).toHaveBeenCalledWith({ text: DOC, from_line: 2, to_line: 4, ask: " rename ", confirmed: false });
    expect(box()).toBeNull();
    expect(v.state.doc.line(2).text).toBe("  let x = 10;");
  });

  it("marks each changed part with Keep and Undo; Undo puts that part's old lines back", async () => {
    const v = setup(async () => ({ edited: "  let x = 10;\n\n  let y = 20;\n  let z = 3;" }));
    openEditBox(v);
    await ask("change");
    expect(parts().map((p) => p.getAttribute("aria-label"))).toEqual([
      "Claude: 1 line added, 1 line removed",
      "Claude: 2 lines added, 1 line removed",
    ]);
    expect(parts()[1]?.querySelector("pre")?.textContent).toBe("  let y = 2;");
    expect(document.querySelectorAll(".cm-agent-added")).toHaveLength(3);
    parts()[1]?.querySelector<HTMLButtonElement>("[aria-label^='Undo']")?.click();
    expect(v.state.doc.toString()).toBe(DOC.replace("x = 1;", "x = 10;"));
    parts()[0]?.querySelector<HTMLButtonElement>("[aria-label^='Keep']")?.click();
    expect(parts()).toEqual([]);
    expect(v.state.doc.toString()).toBe(DOC.replace("x = 1;", "x = 10;"));
  });

  it("undoes a part that only removed lines, also at the end of the file", async () => {
    const v = setup(async () => ({ edited: "  let x = 1;" }), 2, 5);
    openEditBox(v);
    await ask("drop the rest");
    expect(v.state.doc.toString()).toBe("fn a() {\n  let x = 1;");
    expect(parts().map((p) => p.getAttribute("aria-label"))).toEqual(["Claude: 3 lines removed"]);
    parts()[0]?.querySelector<HTMLButtonElement>("[aria-label^='Undo']")?.click();
    expect(v.state.doc.toString()).toBe(DOC);
  });

  it("keeps a part the person types in", async () => {
    const v = setup(async () => ({ edited: "  let x = 10;\n\n  let y = 2;" }));
    openEditBox(v);
    await ask("change");
    expect(parts()).toHaveLength(1);
    v.dispatch({ changes: { from: v.state.doc.line(2).from + 2, insert: "mut " } });
    expect(inlineEdits(v.state).parts).toEqual([]);
    expect(parts()).toEqual([]);
  });

  it("says why it stops: a secret, an error, no change, lines changed meanwhile, Escape", async () => {
    let answer: () => Promise<EditAnswer> = async () => ({ warning: "secret_file" });
    const host = vi.fn((_: EditAsk) => answer());
    const v = setup(host);
    openEditBox(v);
    await ask("change");
    expect(box()?.textContent).toContain("This file may hold secrets.");
    answer = async () => ({ edited: "A" });
    box()?.querySelector<HTMLButtonElement>("button")?.click();
    await vi.waitFor(() => expect(box()).toBeNull());
    expect(host.mock.calls.at(-1)?.[0].confirmed).toBe(true);

    openEditBox(v);
    answer = async () => {
      throw new Error("Claude runs in a terminal.");
    };
    await ask("x");
    expect(box()?.textContent).toContain("Claude runs in a terminal.");
    expect(input().value).toBe("x");

    answer = async () => ({ edited: v.state.doc.line(2).text });
    await ask("x");
    expect(box()?.textContent).toContain("Claude changed nothing.");

    let release = () => {};
    answer = () =>
      new Promise((resolve) => {
        release = () => resolve({ edited: "B" });
      });
    input().value = "y";
    press(input(), "Enter");
    expect(box()?.textContent).toContain("Working");
    v.dispatch({ changes: { from: v.state.doc.line(2).from, insert: "z" } });
    release();
    await vi.waitFor(() => expect(box()?.textContent).toContain("The lines changed meanwhile."));

    answer = () =>
      new Promise((resolve) => {
        release = () => resolve({ edited: "C" });
      });
    press(input(), "Enter");
    press(input(), "Escape");
    expect(box()).toBeNull();
    const before = v.state.doc.toString();
    release();
    await Promise.resolve();
    expect(v.state.doc.toString()).toBe(before);
  });
});
