import { expect, it } from "vitest";
import { span } from "./time";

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
