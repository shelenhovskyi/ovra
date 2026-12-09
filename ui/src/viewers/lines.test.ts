import { describe, expect, it } from "vitest";
import { RENDER_ALL_BELOW, shownWindow, splitSegments, visibleRange } from "./lines";

describe("visibleRange", () => {
  it("renders short lists in full", () => {
    expect(visibleRange(RENDER_ALL_BELOW, 5000, 100, 18)).toEqual({ start: 0, end: RENDER_ALL_BELOW });
  });

  it("windows long lists around the viewport with overscan", () => {
    expect(visibleRange(30_000, 0, 180, 18, 5)).toEqual({ start: 0, end: 15 });
    expect(visibleRange(30_000, 1800, 180, 18, 5)).toEqual({ start: 95, end: 115 });
    expect(visibleRange(30_000, 18 * 30_000, 180, 18, 5)).toEqual({ start: 29_995, end: 30_000 });
  });

  it("still shows rows before the viewport has a height", () => {
    expect(visibleRange(30_000, 0, 0, 18, 5)).toEqual({ start: 0, end: 6 });
  });
});

describe("shownWindow", () => {
  it("is the screen for a list that scrolls on its own", () => {
    expect(shownWindow(120, null, 700)).toEqual({ shift: 0, cap: 700 });
  });

  it("follows a pane that scrolled the list up under its top", () => {
    // The list's top went 4,000 px above the pane's top: rows from there on are on screen.
    expect(shownWindow(-3900, { top: 100, height: 500 }, 700)).toEqual({ shift: 4000, cap: 500 });
  });

  it("starts at the list's top while the list is still below the pane's top", () => {
    expect(shownWindow(300, { top: 100, height: 500 }, 700)).toEqual({ shift: 0, cap: 500 });
  });
});

describe("splitSegments", () => {
  it("cuts inside a segment and keeps each part's colour", () => {
    expect(
      splitSegments(
        [
          { cls: "", text: "    " },
          { cls: "kw", text: "func" },
        ],
        5,
      ),
    ).toEqual([
      [
        { cls: "", text: "    " },
        { cls: "kw", text: "f" },
      ],
      [{ cls: "kw", text: "unc" }],
    ]);
  });
});
