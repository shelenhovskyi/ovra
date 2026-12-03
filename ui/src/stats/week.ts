// The This week page's words and heatmap (docs/specs/week-overview.md).
// Pure functions over `stats.week`; `Week.svelte` draws them.

import type { DayCount, Week } from "../lib/protocol";
import { HEAT_DAYS } from "../lib/protocol/stats";

const DAY_MS = 86_400_000;
const number = new Intl.NumberFormat("en-US");

/** The person's time zone now, minutes east of UTC, as `stats.week` takes it. */
export function offsetMinutes(at: Date = new Date()): number {
  // `getTimezoneOffset` counts west of UTC; -0 is no offset.
  return -at.getTimezoneOffset() || 0;
}

/** `n` with its word, "1 commit", "38 commits". */
export function count(n: number, one: string, many = `${one}s`): string {
  return `${number.format(n)} ${n === 1 ? one : many}`;
}

/** What git did in the range: "38 commits, 214 files". */
export function gitLine(week: Week): string {
  return week.commits === 0 ? "No commits" : `${count(week.commits, "commit")}, ${count(week.files, "file")}`;
}

/** Lines added and removed: "+6,120 −2,870 lines"; null without commits. */
export function linesLine(week: Week): string | null {
  if (week.commits === 0) return null;
  return `+${number.format(week.added)} −${number.format(week.removed)} lines`;
}

/** One heatmap cell: its day, the count and a shade from 0 (none) to 3. */
export type Cell = { day: number; count: number; level: 0 | 1 | 2 | 3 };

/** The day `at` falls on, counted from 1970-01-01, `offset` minutes east of UTC. */
export function dayOf(at: number, offset: number): number {
  return Math.floor((at + offset * 60_000) / DAY_MS);
}

/**
 * The last `HEAT_DAYS` as weeks of seven cells, oldest first, each week from
 * Monday; the first week starts on a Monday before the range and its days
 * before the range are null, as are the days after today in the last week.
 */
export function heatWeeks(days: readonly DayCount[], today: number): (Cell | null)[][] {
  const counts = new Map(days.map((d) => [d.day, d.count]));
  const max = Math.max(0, ...days.map((d) => d.count));
  const first = today - HEAT_DAYS + 1;
  // 1970-01-01 was a Thursday: Monday is 0 here.
  const monday = (day: number) => day - ((day + 3) % 7);
  const weeks: (Cell | null)[][] = [];
  for (let start = monday(first); start <= today; start += 7) {
    const week: (Cell | null)[] = [];
    for (let day = start; day < start + 7; day++) {
      if (day < first || day > today) {
        week.push(null);
        continue;
      }
      const n = counts.get(day) ?? 0;
      week.push({ day, count: n, level: level(n, max) });
    }
    weeks.push(week);
  }
  return weeks;
}

/** A count's shade against the busiest day: none, then thirds. */
function level(n: number, max: number): Cell["level"] {
  if (n === 0 || max === 0) return 0;
  return Math.min(3, Math.ceil((n / max) * 3)) as Cell["level"];
}

/** A cell's tooltip: "Tue 2 Dec: 3 commits or kept tasks". */
export function cellTitle(cell: Cell): string {
  const date = new Date(cell.day * DAY_MS).toLocaleDateString("en-GB", {
    weekday: "short",
    day: "numeric",
    month: "short",
    timeZone: "UTC",
  });
  return cell.count === 0
    ? `${date}: nothing`
    : `${date}: ${count(cell.count, "commit or kept task", "commits or kept tasks")}`;
}
