import { describe, expect, it } from "vitest";
import { columns } from "../viewers/lines";
import { drawnLines, FIRST_DRAW, OVERSCAN, WINDOW_FROM, windowSpans } from "./diff-window";

describe("windowSpans", () => {
  it("draws a short diff whole", () => {
    expect(windowSpans([10, WINDOW_FROM - 10], [0, 100], 20, 5000, 400)).toEqual([
      { start: 0, end: 10 },
      { start: 0, end: WINDOW_FROM - 10 },
    ]);
  });

  it("draws everything where nothing lays out", () => {
    expect(windowSpans([2000], null, 0, 0, 0)).toEqual([{ start: 0, end: 2000 }]);
  });

  it("draws the first lines before the first layout", () => {
    expect(windowSpans([50, 2000, 10], null, null, 0, 0)).toEqual([
      { start: 0, end: 50 },
      { start: 0, end: FIRST_DRAW - 50 },
      { start: 0, end: 0 },
    ]);
  });

  it("draws the lines on screen and a margin around them", () => {
    // Hunk 0: lines at 30..30+1000*20; hunk 1 starts at 20060.
    const spans = windowSpans([1000, 1000], [30, 20060], 20, 10030, 400);
    expect(spans[0]).toEqual({ start: 500 - OVERSCAN, end: 520 + OVERSCAN });
    expect(spans[1]).toEqual({ start: 0, end: 0 });
    const end = windowSpans([1000, 1000], [30, 20060], 20, 19900, 400);
    expect(end[0]?.end).toBe(1000);
    expect(end[1]).toEqual({ start: 0, end: Math.ceil((20300 - 20060) / 20) + OVERSCAN });
  });
});

describe("drawnLines", () => {
  it("keeps a selection's ends drawn, in order", () => {
    expect(drawnLines({ start: 5, end: 8 }, [1, 6, 40])).toEqual([1, 5, 6, 7, 40]);
    expect(drawnLines({ start: 0, end: 2 }, [])).toEqual([0, 1]);
  });
});

describe("columns", () => {
  it("counts tabs to the next stop and wide characters twice", () => {
    expect(columns("ab")).toBe(2);
    expect(columns("a\tb")).toBe(9);
    expect(columns("日本")).toBe(4);
  });
});
