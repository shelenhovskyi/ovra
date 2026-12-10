import { expect, it } from "vitest";
import type { CoordinatorEntry, ReportItem } from "../lib/protocol";
import {
  awayLine,
  awayNext,
  footnotes,
  itemWord,
  keptWords,
  namedFeet,
  reportView,
  shownReports,
  sinceItems,
  withoutAway,
} from "./report";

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
  expect(view.rows.map((r) => r.key)).toEqual(["wants-approval", "ready-for-review", "failed", "no-changes"]);
});

it("words each row as the task list does", () => {
  // A failed task is Failed in the list, retried or not; a finished one by what became of its changes.
  const words = (outcomes: ReportItem["outcome"][]) =>
    reportView(
      outcomes.map((o, i) => item(`s${i}`, o)),
      [],
      title,
    ).rows.map((r) => r.key);
  expect(words([{ state: "failed", message: "x", retried: true }])).toEqual(["failed"]);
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
  expect(sinceItems(entries, 3).map((i) => i.session)).toEqual(["s3", "s2"]);
  expect(sinceItems(entries, 9)).toEqual([]);
  // Only up to when the person came back: what settled after it is said in place.
  expect(sinceItems(entries, 0, 3).map((i) => i.session)).toEqual(["s1"]);
  // A task that brought an answer stays in place, where the answer reads whole.
  expect(sinceItems([report(5, [{ ...item("s4", { state: "done" }), answer: "Three issues." }])], 0)).toEqual([]);
});

it("counts each task once, by its latest report, and leaves what waits to the rows under the line", () => {
  const report = (at_ms: number, items: ReportItem[]): CoordinatorEntry => ({
    id: at_ms,
    at_ms,
    kind: "report",
    items,
  });
  const asks: ReportItem = { ...item("s1", { state: "question" }), text: "Which one?" };
  const entries = [
    report(1, [asks]),
    report(2, [asks, item("s2", { state: "done" })]),
    report(3, [asks, { ...item("s2", { state: "done", decided: "approved" }), text: "Added the screen. Tests pass." }]),
    report(4, [item("s3", { state: "failed", message: "x", retried: false })]),
  ];
  const items = sinceItems(entries, 0);
  // Three reports asked about s1: no "3 need you" over its one row of what waits.
  expect(items.map((i) => i.session)).toEqual(["s3", "s2"]);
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

it("a kept task counts what went into the project, never lists it", () => {
  expect(keptWords(undefined)).toBeNull();
  expect(keptWords([])).toBeNull();
  expect(keptWords(["docs/adr/0140.md"])).toBe("1 file now in the project.");
  expect(keptWords(["a.rs", "b.rs", "c.rs", "d.rs", "e.rs"])).toBe("5 files now in the project.");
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

it("names a task once when its lead answered the person while its parts work", () => {
  // Owner 2026-12-10: a line added to a running task showed its title three times.
  const replied = item("s1", { state: "replied" });
  expect(reportView([replied], ["s1", "s2"], title).working).toEqual(["s2"]);
  const you: CoordinatorEntry = { id: 1, at_ms: 1, kind: "you", text: "mind the speed" };
  const passed: CoordinatorEntry = { id: 2, at_ms: 2, kind: "forwarded", reply_to: 1, task: "t-s1", session: "s1" };
  const report: CoordinatorEntry = { id: 3, at_ms: 3, kind: "report", items: [replied], working: ["s1"] };
  // The Passed on line right above names it: no row of its own.
  expect(shownReports([you, passed, report]).size).toBe(0);
});

it("says what turned ready meanwhile too, and only why a task failed, in plain words", () => {
  const report = (at_ms: number, items: ReportItem[]): CoordinatorEntry => ({
    id: at_ms,
    at_ms,
    kind: "report",
    items,
  });
  const failed = item("s2", { state: "failed", message: "API Error: 529 Overloaded", retried: false });
  const entries = [report(5, [item("s1", { state: "review" }, "Wrote the notes."), failed])];
  const items = sinceItems(entries, 0);
  expect(items.map((i) => i.session)).toEqual(["s1", "s2"]);
  // An agent's last sentence means little alone: the Coordinator says what came of it in place.
  expect(items.map(awayLine)).toEqual([null, "Claude's servers are busy right now."]);
});

it("leaves out of the reports the rows the away block says, only those written while the person was away", () => {
  const report = (at_ms: number, items: ReportItem[]): CoordinatorEntry => ({
    id: at_ms,
    at_ms,
    kind: "report",
    items,
  });
  const before = report(1, [item("s1", { state: "done" })]);
  const during = report(5, [item("s1", { state: "done", decided: "approved" }), item("s2", { state: "done" })]);
  const rows = new Map([
    [1, before.kind === "report" ? before.items : []],
    [5, during.kind === "report" ? during.items : []],
  ]);
  const away = { from: 3, to: 9, done: [item("s1", { state: "done", decided: "approved" })] };
  const left = withoutAway(rows, [before, during], away);
  expect(left.get(1)?.map((i) => i.session)).toEqual(["s1"]);
  expect(left.get(5)?.map((i) => i.session)).toEqual(["s2"]);
  expect(
    withoutAway(rows, [before, during], { from: 3, to: 9, done: [...away.done, item("s2", { state: "done" })] }).has(5),
  ).toBe(false);
  expect(withoutAway(rows, [before, during], null)).toBe(rows);
  // A report after the person came back stays whole.
  expect(
    withoutAway(rows, [before, during], { ...away, to: 4 })
      .get(5)
      ?.map((i) => i.session),
  ).toEqual(["s1", "s2"]);
});

it("hangs a report's tasks under the Coordinator's words that follow it, and keeps one with nothing after in place", () => {
  const one: ReportItem = { task: "t1", session: "s1", outcome: { state: "done" } };
  const entries: CoordinatorEntry[] = [
    { id: 1, at_ms: 1, kind: "you", text: "Look it up" },
    { id: 2, at_ms: 2, kind: "report", items: [one] },
    { id: 3, at_ms: 3, kind: "reacted", to: 1, emoji: "👍" },
    { id: 4, at_ms: 4, kind: "reply", reply_to: 1, text: "It found three." },
    { id: 5, at_ms: 5, kind: "report", items: [{ ...one, task: "t2", session: "s2" }] },
    { id: 6, at_ms: 6, kind: "you", text: "Thanks" },
    { id: 7, at_ms: 7, kind: "reply", reply_to: 6, text: "Sure." },
    { id: 8, at_ms: 8, kind: "report", items: [{ ...one, task: "t3", session: "s3" }] },
  ];
  const shown = new Map([
    [2, [one]],
    [5, [one]],
    [8, [one]],
  ]);
  expect(footnotes(entries, shown)).toEqual(new Map([[4, [2]]]));
});

it("offers one next step after a break: what needs you, then a failure, then a task to look at", () => {
  const done = [
    item("ok", { state: "done" }),
    item("ready", { state: "review" }),
    item("broke", { state: "failed", message: "boom", retried: false }),
  ];
  const asNow = (i: ReportItem) => itemWord(i);
  expect(awayNext(done, true, asNow)?.kind).toBe("needs");
  expect(awayNext(done, false, asNow)).toMatchObject({ kind: "open", session: "broke" });
  expect(awayNext(done.slice(0, 2), false, asNow)).toMatchObject({ kind: "look", session: "ready" });
  // Kept since: nothing left to press.
  expect(awayNext(done.slice(0, 2), false, () => "kept")).toBeNull();
});

it("puts a line under a reply for each task it names that no line there shows, opening its latest report", () => {
  const done: ReportItem = { task: "t1", session: "s1", outcome: { state: "review" } };
  const entries: CoordinatorEntry[] = [
    { id: 1, at_ms: 1, kind: "report", items: [done] },
    { id: 2, at_ms: 2, kind: "report", items: [{ ...done, task: "t2", session: "s2" }] },
    {
      id: 3,
      at_ms: 3,
      kind: "reply",
      reply_to: 0,
      text: "«Update libraries» is done, «Docs» too, «Update libraries» again, «Nope».",
    },
    { id: 4, at_ms: 4, kind: "reply", reply_to: 0, text: "«New one» starts." },
  ];
  const sessionOf = new Map([
    ["Update libraries", "s1"],
    ["Docs", "s2"],
    ["New one", "s3"],
  ]);
  const titles = (text: string) => [...text.matchAll(/«([^»]+)»/g)].map((m) => m[1] ?? "");
  // "Docs" already hangs under the reply as its report's line: not twice.
  const under = (reply: number) => new Set(reply === 3 ? ["s2"] : []);
  expect(namedFeet(entries, sessionOf, titles, under)).toEqual(
    new Map([
      [3, [{ session: "s1", at_ms: 1 }]],
      [4, [{ session: "s3" }]],
    ]),
  );
});
