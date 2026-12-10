import { describe, expect, it } from "vitest";
import { diffLayout, SIDE_MIN_PX, sideRows } from "./side-by-side.svelte";

const line = (kind: string) => ({ kind });

describe("sideRows", () => {
  it("puts each removed line beside the added line in its place, and unchanged lines on both sides", () => {
    const lines = ["context", "removed", "removed", "added", "context", "added", "added", "context"].map(line);
    expect(sideRows(lines)).toEqual([
      { left: 0, right: 0 },
      { left: 1, right: 3 },
      { left: 2, right: null },
      { left: 4, right: 4 },
      { left: null, right: 5 },
      { left: null, right: 6 },
      { left: 7, right: 7 },
    ]);
  });

  it("keeps a note on a row of its own, and an added run before a removed one apart", () => {
    expect(sideRows(["added", "removed", "note"].map(line))).toEqual([
      { left: null, right: 0 },
      { left: 1, right: null },
      { left: 2, right: 2, note: true },
    ]);
  });
});

it("shows side by side only when chosen and the pane is wide enough, and remembers the choice", () => {
  expect(diffLayout.fits(2000)).toBe(false);
  diffLayout.side = true;
  expect([diffLayout.fits(SIDE_MIN_PX), diffLayout.fits(SIDE_MIN_PX - 1)]).toEqual([true, false]);
  expect(localStorage.getItem("ovra.diff.side-by-side")).toBe("1");
  diffLayout.side = false;
  expect(localStorage.getItem("ovra.diff.side-by-side")).toBe("0");
});
