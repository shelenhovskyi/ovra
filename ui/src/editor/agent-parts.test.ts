import { EditorState, Text } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { describe, expect, it, vi } from "vitest";
import { change, review } from "../inbox/fake-review";
import { parseHunks } from "../inbox/hunks";
import { agentFile } from "./agent-file";
import { agentParts, agentPartsExtension, partText, setAgentParts } from "./agent-parts";

const PATCH = [
  "--- a/f.txt",
  "+++ b/f.txt",
  "@@ -1,3 +1,3 @@",
  " a",
  "-b",
  "+B",
  " c",
  "@@ -8,2 +8,1 @@",
  " h",
  "-i",
  "",
].join("\n");
const DOC = Text.of(["a", "B", "c", "d", "e", "f", "g", "h"]);

describe("agentParts", () => {
  it("places each part above its first changed line and leaves out kept parts and parts the text no longer has", () => {
    const hunks = parseHunks(PATCH);
    const parts = agentParts(hunks, new Set(), DOC);
    expect(parts.map((p) => [p.line, p.added, p.removed])).toEqual([
      [2, [2], 1],
      [8, [], 1],
    ]);
    expect(parts.map(partText)).toEqual(["Claude: 1 line added, 1 line removed", "Claude: 1 line removed"]);
    expect(agentParts(hunks, new Set([hunks[0]?.key ?? ""]), DOC).map((p) => p.line)).toEqual([8]);
    // The person's text differs from the diff's: that part is not offered.
    const edited = Text.of(["a", "mine", "c", "d", "e", "f", "g", "h"]);
    expect(agentParts(hunks, new Set(), edited).map((p) => p.line)).toEqual([8]);
  });

  it("shows the parts with Keep and Undo, and hides them on any edit", () => {
    const hunks = parseHunks(PATCH);
    const view = new EditorView({ state: EditorState.create({ doc: DOC, extensions: agentPartsExtension() }) });
    const keep = vi.fn();
    const undo = vi.fn();
    view.dispatch({ effects: setAgentParts.of({ parts: agentParts(hunks, new Set(), DOC), actions: { keep, undo } }) });
    const parts = () => [...view.dom.querySelectorAll<HTMLElement>("[data-testid=agent-part]")];
    expect(parts().map((p) => p.getAttribute("aria-label"))).toEqual([
      "Claude: 1 line added, 1 line removed",
      "Claude: 1 line removed",
    ]);
    parts()[0]?.querySelector<HTMLButtonElement>("[aria-label^='Keep this part']")?.click();
    parts()[1]?.querySelector<HTMLButtonElement>("[aria-label^='Undo this part']")?.click();
    expect([keep.mock.calls, undo.mock.calls]).toEqual([[[hunks[0]?.key]], [[hunks[1]?.key]]]);
    view.dispatch({ changes: { from: 0, insert: "x" } });
    expect(parts()).toEqual([]);
    view.destroy();
  });
});

describe("agentFile", () => {
  it("takes only a waiting direct review whose agent alone changed the file", () => {
    const mine = review("r1", { files: [change("f.txt")] });
    expect(agentFile([mine], "p1", "f.txt")).toEqual({ id: "r1", path: "f.txt" });
    for (const other of [
      review("r2", { mode: "isolated", files: [change("f.txt")] }),
      review("r3", { state: "approved", files: [change("f.txt")] }),
      review("r4", { files: [change("f.txt", { by: "both" })] }),
      review("r5", { files: [change("f.txt", { kind: "deleted" })] }),
    ])
      expect(agentFile([other], "p1", "f.txt"), other.id).toBeNull();
    expect(agentFile([mine], "p2", "f.txt")).toBeNull();
  });
});
