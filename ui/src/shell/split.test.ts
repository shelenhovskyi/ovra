import { afterEach, expect, it } from "vitest";
import {
  clampList,
  HANDLE,
  LIST_MAX,
  LIST_MIN,
  listMax,
  loadSplit,
  SIDE_MIN,
  saveSplit,
  sideMax,
  sideShare,
} from "./split";

afterEach(() => localStorage.clear());

it("keeps the dragged widths across restarts and drops what it cannot read", () => {
  expect(loadSplit()).toEqual({ list: null, side: null });
  saveSplit({ list: 320, side: 0.45 });
  expect(loadSplit()).toEqual({ list: 320, side: 0.45 });
  saveSplit({ list: null, side: null });
  expect(localStorage.getItem("ovra.split")).toBeNull();
  localStorage.setItem("ovra.split", JSON.stringify({ list: 5000, side: "half" }));
  expect(loadSplit()).toEqual({ list: null, side: null });
  localStorage.setItem("ovra.split", "{");
  expect(loadSplit()).toEqual({ list: null, side: null });
});

it("keeps the list and the side inside their limits, the conversation never under its least", () => {
  expect(clampList(10, 1400)).toBe(LIST_MIN);
  expect(clampList(900, 1400)).toBe(LIST_MAX);
  // A narrow window: the conversation keeps 360 px, the list its least.
  expect(listMax(700)).toBe(332);
  expect(listMax(400)).toBe(LIST_MIN);
  expect(sideMax(1000)).toBe(632);
  expect(sideShare(100, 1000)).toBe(SIDE_MIN / 1000);
  expect(sideShare(900, 1000)).toBe(0.632);
  expect(sideShare(500, 1000)).toBe(0.5);
  expect(sideShare(500, 0)).toBeNull();
});
