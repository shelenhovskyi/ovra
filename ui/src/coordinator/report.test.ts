import { expect, it } from "vitest";
import type { CoordinatorEntry, ReportItem } from "../lib/protocol";
import { keptWords, reportView, shownReports, sinceWords } from "./report";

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
  expect(view.rows.map((r) => r.key)).toEqual(["wants-approval", "ready-for-review", "stopped", "no-changes"]);
});

it("words each row as the task list does", () => {
  // A failed task is Stopped in the list, retried or not; a finished one by what became of its changes.
  const words = (outcomes: ReportItem["outcome"][]) =>
    reportView(
      outcomes.map((o, i) => item(`s${i}`, o)),
      [],
      title,
    ).rows.map((r) => r.key);
  expect(words([{ state: "failed", message: "x", retried: true }])).toEqual(["stopped"]);
  expect(
    words([
      { state: "done", decided: "approved" },
      { state: "done", decided: "rejected" },
      { state: "done", decided: "published" },
      { state: "done" },
    ]),
  ).toEqual(["kept", "discarded", "ready-for-review", "no-changes"]);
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

it("a kept task names what went into the project, a few files at most", () => {
  expect(keptWords(undefined)).toBeNull();
  expect(keptWords([])).toBeNull();
  expect(keptWords(["docs/adr/0140.md"])).toBe("Now in the project: docs/adr/0140.md.");
  expect(keptWords(["a.rs", "b.rs", "c.rs", "d.rs", "e.rs"])).toBe("Now in the project: a.rs, b.rs, c.rs and 2 more.");
});

it("leaves out a task whose Started line is right above, as one task", () => {
  const started = (id: number, session: string): CoordinatorEntry => ({
    id,
    at_ms: id,
    kind: "started",
    reply_to: 1,
    task: `t-${session}`,
    session,
  });
  const report = (id: number, items: ReportItem[]): CoordinatorEntry => ({ id, at_ms: id, kind: "report", items });
  const you: CoordinatorEntry = { id: 1, at_ms: 1, kind: "you", text: "fix it" };
  const done = (s: string) => item(s, { state: "done" });
  // Started s1, then its report: one row, the Started line.
  expect(shownReports([you, started(2, "s1"), report(3, [done("s1")])]).size).toBe(0);
  // Another task in the same report still shows.
  expect(shownReports([you, started(2, "s1"), report(3, [done("s1"), done("s2")])]).get(3)).toEqual([done("s2")]);
  // Files it put into the project are said only there: the row stays.
  const kept = { ...done("s1"), kept: ["a.rs"] };
  expect(shownReports([you, started(2, "s1"), report(3, [kept])]).get(3)).toEqual([kept]);
  // Words between: the report shows it again.
  const reply: CoordinatorEntry = { id: 4, at_ms: 4, kind: "reply", reply_to: 1, text: "ok" };
  expect(shownReports([you, started(2, "s1"), reply, report(5, [done("s1")])]).get(5)).toEqual([done("s1")]);
});
