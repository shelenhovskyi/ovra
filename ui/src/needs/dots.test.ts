import { describe, expect, it } from "vitest";
import type { Card } from "../home/cards";
import { DOTS_MAX, dots } from "./dots";

const card = (id: string, word: Card["word"], needs: Card["needs"] = null): Card => ({
  id,
  title: id,
  word,
  needs,
  line: "",
  since: null,
  parts: [],
  repos: [],
  column: "working",
  follows: null,
  after: null,
});

describe("Needs you dots", () => {
  it("puts what waits first, then what works, and leaves out queued and finished tasks", () => {
    const got = dots([
      card("w", "working"),
      card("q", "queued"),
      card("k", "kept"),
      card("a", "wants-approval", "approval"),
      card("r", "ready-for-review", "review"),
    ]);
    expect(got.dots.map((d) => [d.id, d.kind])).toEqual([
      ["a", "needs-you"],
      ["r", "ready"],
      ["w", "working"],
    ]);
    expect(got.more).toBe(0);
  });

  it("draws a few and counts the rest", () => {
    const got = dots(Array.from({ length: DOTS_MAX + 2 }, (_, i) => card(`t${i}`, "working")));
    expect(got.dots).toHaveLength(DOTS_MAX);
    expect(got.more).toBe(2);
  });

  it("leaves out what works when told to, as the list in sight shows it", () => {
    const got = dots([card("w", "working"), card("a", "wants-approval", "approval")], { working: false });
    expect(got.dots.map((d) => d.id)).toEqual(["a"]);
  });
});
