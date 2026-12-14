import { expect, it } from "vitest";
import { cutShort, failureLine, outputLines, plainLines } from "./check-output";

it("shows a short output whole", () => {
  expect(outputLines(["a", "b"], 3)).toEqual(["a", "b"]);
});

it("shows the earlier lines that name a failure above the end of a long output", () => {
  const lines = ["running", "test x ... FAILED", "ok", "ok", "error[E0308]: mismatched types", "ok", "ok", "end"];
  expect(outputLines(lines, 2)).toEqual(["test x ... FAILED", "error[E0308]: mismatched types", "…", "ok", "end"]);
  expect(outputLines(["a", "b", "c"], 2)).toEqual(["…", "b", "c"]);
});

it("tells failure lines from passing ones", () => {
  for (const line of [
    "FAIL src/a.test.ts",
    "thread 'x' panicked at",
    "Error: boom",
    "not ok 3 - adds",
    "  ✗ adds",
    "Tests: 1 failed",
  ])
    expect(failureLine(line), line).toBe(true);
  for (const line of ["test result: ok. 3 passed; 0 failed", "ok 1 - adds", "compiling errors.rs"])
    expect(failureLine(line), line).toBe(false);
});

it("drops colour codes", () => {
  expect(plainLines(["\u001b[31mFAIL\u001b[0m a"])).toEqual(["FAIL a"]);
  expect(plainLines([])).toEqual([]);
});

it("says the output is cut short even when the failing lines fill the gap exactly", () => {
  const lines = ["FAIL a", "hidden", ...Array.from({ length: 20 }, (_, i) => `ok ${i}`)];
  expect(outputLines(lines)).toHaveLength(lines.length);
  expect(outputLines(lines)).not.toContain("hidden");
  expect(cutShort(lines)).toBe(true);
  expect(cutShort(lines.slice(2))).toBe(false);
});
