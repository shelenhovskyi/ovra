import { expect, it } from "vitest";
import { aheadText, elapsed, span } from "./time";

it("says a moment ahead by its time, its day and time within the week", () => {
  const now = new Date(2026, 11, 2, 15, 0).getTime();
  const at = (day: number, h: number, m: number) => aheadText(new Date(2026, 11, day, h, m).getTime(), now);
  expect([at(2, 18, 40), at(3, 9, 5), at(5, 18, 0)]).toEqual(["18:40", "tomorrow 09:05", "Sat 18:00"]);
});

it("says a span in one rounded-down unit", () => {
  const min = 60_000;
  expect([0, 59_999, min, 9.9 * min, 60 * min, 119 * min, 24 * 60 * min, 50 * 60 * min].map(span)).toEqual([
    "under 1 min",
    "under 1 min",
    "1 min",
    "9 min",
    "1 h",
    "1 h",
    "1 day",
    "2 days",
  ]);
});

it("says how long something runs in seconds, then minutes and seconds", () => {
  expect([elapsed(4200), elapsed(125_000)]).toEqual(["4s", "2m 05s"]);
});
