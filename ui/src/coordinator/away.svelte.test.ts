import { afterEach, expect, it } from "vitest";
import { awayWatch } from "./away.svelte";

afterEach(() => awayWatch.reset());

it("keeps a break of ten minutes or more, taken once by each project's page", () => {
  awayWatch.visibility(true, 0);
  awayWatch.visibility(false, 5 * 60_000);
  expect(awayWatch.take("p1")).toBeNull();
  awayWatch.visibility(true, 10 * 60_000);
  awayWatch.visibility(false, 50 * 60_000);
  expect(awayWatch.take("p1")).toEqual({ from: 10 * 60_000, to: 50 * 60_000, words: "40 min" });
  expect(awayWatch.take("p1")).toBeNull();
  expect(awayWatch.take("p2")?.from).toBe(10 * 60_000);
});
