import { expect, it } from "vitest";
import type { BoardEntry } from "../lib/protocol";
import type { Need } from "../needs/queue";
import { changeNote, decided, groups, toSend } from "./questions";

function question(
  lead: string,
  task: string,
  id: string,
  extra: Partial<Extract<BoardEntry["body"], { kind: "question" }>> = {},
): Need {
  const entry: BoardEntry = {
    id,
    author: { kind: "worker", name: "lint" },
    body: { kind: "question", to: { kind: "person" }, text: `Q ${id}`, ...extra },
  };
  return {
    what: "question",
    entry,
    key: `question:${task}:${id}`,
    kind: "question",
    lead,
    session: lead,
    task,
    since: 1,
  };
}

it("groups questions by task, keeps the list's order and starts each answer at the recommendation", () => {
  const list: Need[] = [
    question("s1", "t1", "b1", { options: ["Keep", "Drop"], recommended: 1 }),
    question("s2", "t2", "b4", { options: ["Light", "Dark"] }),
    question("s1", "t1", "b2"),
    { what: "plan", key: "plan:s3", kind: "question", lead: "s3", session: "s3", task: null, since: null },
  ];
  const drawn = groups(list, new Map([["question:t2:b4", 0]]));
  expect(drawn.map((g) => [g.lead, g.rows.map((r) => [r.entry.id, r.answer])])).toEqual([
    [
      "s1",
      [
        ["b1", 1],
        ["b2", null],
      ],
    ],
    ["s2", [["b4", 0]]],
  ]);
  // Send posts the shown option's words; a question without one waits for the person's own.
  expect(toSend(drawn).map(({ key: _, ...a }) => a)).toEqual([
    { task: "t1", question: "b1", text: "Drop" },
    { task: "t2", question: "b4", text: "Light" },
  ]);
  // Words typed for a row go in place of its option; blank words leave the option.
  const typed = groups(
    list,
    new Map(),
    new Map([
      ["question:t1:b2", " Only on iOS "],
      ["question:t1:b1", "  "],
    ]),
  );
  expect(toSend(typed).map(({ key: _, ...a }) => a)).toEqual([
    { task: "t1", question: "b1", text: "Drop" },
    { task: "t1", question: "b2", text: "Only on iOS" },
  ]);
});

it("lists what Ovra decided after 30 minutes until the person changes it, puts it away or a day passes", () => {
  const ask: BoardEntry = {
    id: "b1",
    author: { kind: "worker", name: "lint" },
    body: { kind: "question", to: { kind: "person" }, text: "Dark too?", options: ["Light", "Both"], recommended: 0 },
  };
  const took: BoardEntry = {
    id: "b2",
    author: { kind: "ovra" },
    body: { kind: "answer", question: "b1", text: "Light. No answer from the person in 30 minutes…" },
    at_ms: 1_000,
  };
  const boards = new Map([["t1", [ask, took]]]);
  const tasks = new Map([["t1", "s1"]]);
  expect(decided(boards, tasks, new Set(), 2_000).map((d) => [d.key, d.text, d.taken])).toEqual([
    ["decided:t1:b2", "Dark too?", 0],
  ]);
  expect(decided(boards, tasks, new Set(["decided:t1:b2"]), 2_000)).toEqual([]);
  expect(decided(boards, tasks, new Set(), 1_000 + 25 * 3_600_000)).toEqual([]);
  const change: BoardEntry = {
    id: "b3",
    author: { kind: "person" },
    body: { kind: "note", text: changeNote(ask, "Both") },
  };
  expect(change.body.kind === "note" && change.body.text).toBe('Changed my answer to b1 ("Dark too?"): Both');
  expect(decided(new Map([["t1", [ask, took, change]]]), tasks, new Set(), 2_000)).toEqual([]);
});
