import { describe, expect, it } from "vitest";
import { CHUNK, chunksOf, estimate } from "./chunks";

describe("chunksOf", () => {
  it("cuts a part into chunks of CHUNK lines, the last one shorter", () => {
    expect(chunksOf("2", CHUNK * 2 + 3)).toEqual([
      { id: "2#0", start: 0, count: CHUNK },
      { id: "2#1", start: CHUNK, count: CHUNK },
      { id: "2#2", start: CHUNK * 2, count: 3 },
    ]);
    expect(chunksOf("0", 0)).toEqual([]);
  });
});

describe("estimate", () => {
  it("counts a row's least height, and long lines by how many times they wrap", () => {
    const m = { line: 16, row: 20, cols: 10 };
    expect(estimate([{ kind: "added", text: "short", new: 1 }], m)).toBe(20);
    // 25 columns wrap to three lines of 16 px.
    expect(estimate([{ kind: "removed", text: "x".repeat(25), old: 1 }], m)).toBe(48);
  });
});
