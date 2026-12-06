import { afterEach, expect, it } from "vitest";
import { panes, setStacked, setWide, stackedShare, wideWidth } from "./panes-split.svelte";

afterEach(() => {
  setWide(null, 0);
  setStacked(null, 0);
  localStorage.clear();
});

it("keeps the files between their least width and room for the editor, and their share of the height in bounds", () => {
  expect(wideWidth(100, 1000)).toBe(160);
  expect(wideWidth(400.4, 1000)).toBe(400);
  expect(wideWidth(900, 1000)).toBe(760);
  expect(stackedShare(300, 1000)).toBe(0.7);
  expect(stackedShare(10, 1000)).toBe(0.85);
  expect(stackedShare(990, 1000)).toBe(0.15);
  expect(stackedShare(100, 0)).toBe(0.4);
});

it("remembers the line where the person left it, and a reset forgets it", () => {
  setWide(320, 1000);
  setStacked(600, 1000);
  expect(panes).toEqual({ wide: 320, stacked: 0.4 });
  expect(JSON.parse(localStorage.getItem("ovra.code.panes") ?? "{}")).toEqual({ wide: 320, stacked: 0.4 });
  setWide(null, 1000);
  expect(panes.wide).toBeNull();
});
