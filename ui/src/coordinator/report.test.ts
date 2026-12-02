import { expect, it } from "vitest";
import type { CoordinatorEntry, ReportItem } from "../lib/protocol";
import { repeatsWaits, reportView, sinceWords } from "./report";

const item = (session: string, outcome: ReportItem["outcome"], text?: string): ReportItem => ({
  task: `t-${session}`,
  session,
  outcome,
  ...(text ? { text } : {}),
});
const title = (session: string) => ({ s1: "Fix the login", s2: "Add a dark theme", s3: "Update docs" })[session] ?? "?";

it("says what one task came to in one sentence", () => {
  expect(reportView([item("s1", { state: "done" }, "fixed it.")], [], title).lead).toBe('"Fix the login" is done.');
  const failed = { state: "failed", message: "API Error", retried: true } as const;
  expect(reportView([item("s1", failed)], ["s3"], title).lead).toBe(
    '"Fix the login" failed again after I retried it. 1 still working.',
  );
});

it("counts several and lists what needs the person first", () => {
  const view = reportView(
    [
      item("s1", { state: "done" }),
      item("s3", { state: "failed", message: "x", retried: false }),
      item("s2", { state: "approval" }),
      item("s2", { state: "review" }),
    ],
    [],
    title,
  );
  expect(view.lead).toBe("4 tasks: 2 need you, 1 failed, 1 done.");
  expect(view.rows.map((r) => r.word)).toEqual(["Wants approval", "Ready for review", "Failed", "Done"]);
});

it("sums the reports written while the person was away", () => {
  const report = (at_ms: number, items: ReportItem[]): CoordinatorEntry => ({
    id: at_ms,
    at_ms,
    kind: "report",
    items,
  });
  const entries = [
    report(1, [item("s1", { state: "done" })]),
    report(5, [item("s2", { state: "done" }), item("s3", { state: "failed", message: "x", retried: false })]),
  ];
  expect(sinceWords(entries, 3)).toBe("1 failed, 1 done");
  expect(sinceWords(entries, 9)).toBeNull();
});

it("leaves out a report that only says what the rows of what waits say already", () => {
  const asks = [item("s1", { state: "question" }), item("s2", { state: "approval" })];
  expect(repeatsWaits(asks, new Set(["s1", "s2"]))).toBe(true);
  // Once one of them no longer waits, or the report says more, it shows.
  expect(repeatsWaits(asks, new Set(["s1"]))).toBe(false);
  expect(repeatsWaits([...asks, item("s3", { state: "done" })], new Set(["s1", "s2", "s3"]))).toBe(false);
  expect(repeatsWaits([], new Set())).toBe(false);
});
