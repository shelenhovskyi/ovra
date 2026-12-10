import { describe, expect, it } from "vitest";
import { isMarkKind, marksOf, sameMarks } from "./scroll-marks";

describe("marksOf", () => {
  it("marks nothing on a conversation of three screens or less", () => {
    expect(marksOf([{ kind: "mine", top: 100 }], 3000, 1000)).toEqual([]);
    expect(marksOf([{ kind: "mine", top: 100 }], 5000, 0)).toEqual([]);
  });

  it("places each row by its share of the content, in order", () => {
    const marks = marksOf(
      [
        { kind: "error", top: 3000 },
        { kind: "mine", top: 0 },
        { kind: "waits", top: 4000 },
      ],
      4000,
      1000,
    );
    expect(marks).toEqual([
      { kind: "mine", top: 0, at: 0 },
      { kind: "error", top: 3000, at: 0.75 },
      { kind: "waits", top: 4000, at: 1 },
    ]);
  });

  it("joins ticks that would touch, keeping an error over a question over the person's words", () => {
    const marks = marksOf(
      [
        { kind: "mine", top: 1000 },
        { kind: "error", top: 1005 },
        { kind: "waits", top: 1010 },
      ],
      10000,
      1000,
    );
    expect(marks).toEqual([{ kind: "error", top: 1005, at: 0.1 }]);
  });
});

it("tells mark kinds and equal lists", () => {
  expect([
    isMarkKind("mine"),
    isMarkKind("waits"),
    isMarkKind("error"),
    isMarkKind("x"),
    isMarkKind(undefined),
  ]).toEqual([true, true, true, false, false]);
  const a = marksOf([{ kind: "mine", top: 10 }], 5000, 1000);
  expect(sameMarks(a, marksOf([{ kind: "mine", top: 10 }], 5000, 1000))).toBe(true);
  expect(sameMarks(a, marksOf([{ kind: "error", top: 10 }], 5000, 1000))).toBe(false);
});
