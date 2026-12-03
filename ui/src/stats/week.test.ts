import { describe, expect, it } from "vitest";
import type { Week } from "../lib/protocol";
import { cellTitle, count, dayOf, gitLine, heatWeeks, linesLine, offsetMinutes } from "./week";

const week = (over: Partial<Week> = {}): Week => ({
  commits: 38,
  files: 214,
  added: 6120,
  removed: 2870,
  kept: 17,
  discarded: 3,
  most_changed: [],
  days: [],
  streak: 9,
  ...over,
});

describe("week words", () => {
  it("says what git did, or that nothing was committed", () => {
    expect(gitLine(week())).toBe("38 commits, 214 files");
    expect(linesLine(week())).toBe("+6,120 −2,870 lines");
    expect(gitLine(week({ commits: 1, files: 1 }))).toBe("1 commit, 1 file");
    expect(gitLine(week({ commits: 0 }))).toBe("No commits");
    expect(linesLine(week({ commits: 0 }))).toBeNull();
    expect(count(1, "day")).toBe("1 day");
  });

  it("takes the time zone east of UTC and counts days in it", () => {
    const at = new Date(2026, 11, 3, 12);
    expect(offsetMinutes(at)).toBe(-at.getTimezoneOffset() || 0);
    expect(dayOf(Date.UTC(1970, 0, 2, 23), 0)).toBe(1);
    expect(dayOf(Date.UTC(1970, 0, 2, 23), 60)).toBe(2);
  });
});

describe("heatWeeks", () => {
  // 2026-12-03 is a Thursday.
  const today = Date.UTC(2026, 11, 3) / 86_400_000;

  it("lays 84 days out in weeks from Monday, shaded against the busiest day", () => {
    const weeks = heatWeeks(
      [
        { day: today, count: 4 },
        { day: today - 1, count: 1 },
      ],
      today,
    );
    const cells = weeks.flat().filter((c) => c !== null);
    expect(cells).toHaveLength(84);
    expect(weeks.every((w) => w.length === 7)).toBe(true);
    const last = weeks.at(-1) ?? [];
    // Monday to Thursday, then days still to come.
    expect(last.map((c) => c?.level ?? null)).toEqual([0, 0, 1, 3, null, null, null]);
    expect(cellTitle(last[3] ?? { day: today, count: 0, level: 0 })).toBe("Thu 3 Dec: 4 commits or kept tasks");
    expect(cellTitle({ day: today, count: 0, level: 0 })).toBe("Thu 3 Dec: nothing");
  });
});
