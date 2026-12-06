import { afterEach, describe, expect, it } from "vitest";
import type { ContextWarning, Request } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { changed, cut, describeView, registerViewSource, sees, type View, viewItems } from "./sees.svelte";

const file: View = {
  kind: "view",
  tab: "files",
  path: "decisions/0003-swift6.md",
  lines: [1, 40],
  cursor: 12,
};

/** A core that marks the items `mark` says, and records each check. */
function core(mark: (items: View[]) => (ContextWarning | null)[] | "refuse"): {
  transport: Transport;
  calls: Request[];
} {
  const calls: Request[] = [];
  const transport = {
    call: async (request: Request) => {
      calls.push(request);
      if (request.method !== "context.check") throw new Error("unexpected");
      const notes = mark(request.params.items as View[]);
      if (notes === "refuse") throw new Error("forbidden");
      return { type: "context.checked", data: { notes } };
    },
  } as unknown as Transport;
  return { transport, calls };
}

let off: (() => void) | null = null;
function showing(view: View | null): void {
  off?.();
  off = registerViewSource(() => view);
}

afterEach(() => {
  off?.();
  off = null;
  sees.set(false);
});

describe("the chip", () => {
  it("names the file and the lines on screen, or what is selected, and says the rest in its tooltip", () => {
    expect(describeView(file)).toEqual({
      label: "0003-swift6.md · lines 1–40",
      title: "The agent sees: Files tab, decisions/0003-swift6.md, lines 1–40, cursor on line 12",
    });
    expect(describeView({ ...file, selected_lines: [3, 3], selected: "x" }).label).toBe(
      "0003-swift6.md · selected line 3",
    );
    expect(describeView({ kind: "view", tab: "preview" }).label).toBe("Preview");
    expect(describeView(null).label).toBe("Nothing open");
  });
});

describe("a message", () => {
  it("says only what changed: nothing when nothing did, the same selection by its lines alone", () => {
    expect(changed(file, undefined)).toEqual(file);
    expect(changed(file, { ...file })).toBeNull();
    const selected: View = { ...file, selected_lines: [3, 4], selected: "fn main" };
    expect(changed({ ...selected, lines: [2, 41] }, selected)).toEqual({
      ...file,
      lines: [2, 41],
      selected_lines: [3, 4],
    });
    expect(changed(selected, file)).toEqual(selected);
  });

  it("cuts a long selection short", () => {
    const text = "é".repeat(5000);
    const short = cut(text);
    expect(new TextEncoder().encode(short.slice(0, -1)).length).toBeLessThanOrEqual(4096);
    expect(short.endsWith("…")).toBe(true);
  });

  it("carries nothing while the switch is off, and the view once per change while on", async () => {
    const { transport, calls } = core((items) => items.map(() => null));
    showing(file);
    expect((await viewItems(transport, "p1", "s1", "s1")).items).toEqual([]);
    expect(calls).toHaveLength(0);
    sees.set(true);
    const first = await viewItems(transport, "p1", "s1", "s1");
    expect(first.items).toEqual([file]);
    first.sent();
    expect((await viewItems(transport, "p1", "s1", "s1")).items).toEqual([]);
    // A new task's box always sends it whole.
    const fresh = await viewItems(transport, "p1", "new:p1", null);
    fresh.sent();
    expect((await viewItems(transport, "p1", "new:p1", null)).items).toEqual([file]);
  });

  it("leaves out a file or selection that may hold a secret, and keeps the tab when the core refuses the path", async () => {
    sees.set(true);
    const selected: View = { ...file, selected_lines: [3, 3], selected: "ghp_token" };
    showing(selected);
    const secretText = core(() => [null, "secret_text"]);
    expect((await viewItems(secretText.transport, "p1", "s2", "s2")).items).toEqual([file]);
    const secretFile = core(() => ["secret_file", "secret_file"]);
    expect((await viewItems(secretFile.transport, "p1", "s3", "s3")).items).toEqual([{ kind: "view", tab: "files" }]);
    const outside = core(() => "refuse");
    expect((await viewItems(outside.transport, "p1", "s4", "s4")).items).toEqual([{ kind: "view", tab: "files" }]);
  });
});
