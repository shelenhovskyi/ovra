import { expect, it } from "vitest";
import type { CoordinatorEntry, ReportItem } from "../lib/protocol";
import { codeSpans, reportView, shownReports, sinceWords } from "./report";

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
    '"Fix the login" stopped: it failed again after I retried it. 1 still working.',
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
  expect(view.lead).toBe("4 tasks: 2 need you, 1 stopped, 1 done.");
  expect(view.rows.map((r) => r.word)).toEqual(["Wants approval", "Ready for review", "Stopped", "No changes"]);
});

it("words each row as the task list does", () => {
  // A failed task is Stopped in the list, retried or not; a finished one by what became of its changes.
  const words = (outcomes: ReportItem["outcome"][]) =>
    reportView(
      outcomes.map((o, i) => item(`s${i}`, o)),
      [],
      title,
    ).rows.map((r) => r.word);
  expect(words([{ state: "failed", message: "x", retried: true }])).toEqual(["Stopped"]);
  expect(
    words([
      { state: "done", decided: "approved" },
      { state: "done", decided: "rejected" },
      { state: "done", decided: "published" },
      { state: "done" },
    ]),
  ).toEqual(["Kept", "Discarded", "Ready for review", "No changes"]);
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
  expect(sinceWords(entries, 3)).toBe("1 stopped, 1 done");
  expect(sinceWords(entries, 9)).toBeNull();
});

it("shows each task once, in its latest report, and leaves what needs the person to the rows of what waits", () => {
  const report = (id: number, items: ReportItem[]): CoordinatorEntry => ({ id, at_ms: id, kind: "report", items });
  const shown = shownReports([
    report(1, [item("s1", { state: "approval" }), item("s2", { state: "done" })]),
    { id: 2, at_ms: 2, kind: "you", text: "go on" },
    report(3, [item("s1", { state: "review" }), item("s3", { state: "failed", message: "x", retried: false })]),
    report(4, [item("s1", { state: "done", decided: "approved" })]),
  ]);
  // s2 stays where it was reported; s1 shows only as done, at the end; s3 stopped once.
  expect([...shown].map(([id, items]) => [id, items.map((i) => i.session)])).toEqual([
    [4, ["s1"]],
    [3, ["s3"]],
    [1, ["s2"]],
  ]);
  expect(shownReports([report(1, [item("s1", { state: "question" })])]).size).toBe(0);
});

it("shows code in backticks as code and drops bold marks", () => {
  expect(codeSpans("Added `slugify` to **src/text.js**")).toEqual([
    { text: "Added ", code: false },
    { text: "slugify", code: true },
    { text: " to src/text.js", code: false },
  ]);
  // A backtick without its partner stays plain.
  expect(codeSpans("a `b` c `d")).toEqual([
    { text: "a ", code: false },
    { text: "b", code: true },
    { text: " c ", code: false },
    { text: "d", code: false },
  ]);
});
