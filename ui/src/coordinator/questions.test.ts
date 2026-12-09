import { expect, it } from "vitest";
import type { BoardEntry } from "../lib/protocol";
import type { Need } from "../needs/queue";
import { answeredByYou, askedLine, changeNote, decided, groups, toSend, undoNote } from "./questions";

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

it("sends the ticked options of a question that takes several, the suggestion ticked at first", () => {
  const several = question("s1", "t1", "b1", { options: ["Apple", "Google", "Email"], recommended: 1, multiple: true });
  expect(groups([several], new Map())[0]?.rows[0]?.ticks).toEqual([1]);
  expect(toSend(groups([several], new Map(), new Map(), new Map([["question:t1:b1", [2, 0]]])))[0]?.text).toBe(
    "Apple; Email",
  );
  // All unticked: nothing to send.
  expect(toSend(groups([several], new Map(), new Map(), new Map([["question:t1:b1", []]])))).toEqual([]);
});

it("offers a step for the person as its two buttons' words, none picked", () => {
  const step = question("s1", "t1", "b1", { done: "Done", fallback: "Do it for me" });
  const [group] = groups([step], new Map([["question:t1:b1", 1]]));
  expect(group?.rows[0]?.choices.options).toEqual(["Done", "Do it for me"]);
  expect(toSend(groups([step], new Map())).length).toBe(0);
  expect(toSend(groups([step], new Map([["question:t1:b1", 1]])))[0]?.text).toBe("Do it for me");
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
  // A sites request Ovra answered itself at Bypass decided nothing for the person.
  const sites: BoardEntry = {
    id: "b4",
    author: { kind: "worker", name: "lint" },
    body: { kind: "question", to: { kind: "person" }, text: "It calls Apple's server.", must_answer: true },
  };
  const notNeeded: BoardEntry = {
    id: "b5",
    author: { kind: "ovra" },
    body: { kind: "answer", question: "b4", text: "Not needed: this task runs at Bypass…" },
    at_ms: 1_000,
  };
  expect(decided(new Map([["t1", [sites, notNeeded]]]), tasks, new Set(), 2_000)).toEqual([]);
});

it("traces the person's own answers for a day: an Apply of sites alone can be undone, the rest changed", () => {
  const ask: BoardEntry = {
    id: "b1",
    author: { kind: "coordinator" },
    body: {
      kind: "question",
      to: { kind: "person" },
      text: "Which apps?",
      options: ["Website", "Website and phone app"],
    },
  };
  const said: BoardEntry = {
    id: "b2",
    author: { kind: "person" },
    body: { kind: "answer", question: "b1", text: "Website and phone app" },
    at_ms: 1_000,
  };
  const site: BoardEntry = {
    id: "b3",
    author: { kind: "worker", name: "apple-server" },
    body: {
      kind: "question",
      to: { kind: "person" },
      text: "Allow the site?",
      settings: [{ key: "site", site: { host: "appleid.apple.com" } }],
    },
  };
  const applied: BoardEntry = {
    id: "b4",
    author: { kind: "person" },
    body: { kind: "answer", question: "b3", text: "Applied: Network: allow appleid.apple.com." },
    at_ms: 1_000,
  };
  const tasks = new Map([["t1", "s1"]]);
  const rows = answeredByYou(new Map([["t1", [ask, said, site, applied]]]), tasks, new Set(), 2_000);
  expect(rows.map((r) => [r.key, r.answer, r.sites])).toEqual([
    ["answered:t1:b2", "Website and phone app", null],
    ["answered:t1:b4", "Applied: Network: allow appleid.apple.com.", [{ host: "appleid.apple.com" }]],
  ]);
  expect(answeredByYou(new Map([["t1", [ask, said]]]), tasks, new Set(), 1_000 + 25 * 60 * 60_000)).toEqual([]);
  const undone: BoardEntry = {
    id: "b5",
    author: { kind: "person" },
    body: { kind: "note", text: undoNote(site, [{ host: "appleid.apple.com" }]) },
  };
  expect(undone.body.kind === "note" && undone.body.text).toBe(
    "Undid my answer to b3: appleid.apple.com no longer allowed.",
  );
  expect(
    answeredByYou(new Map([["t1", [ask, said, site, applied, undone]]]), tasks, new Set(["answered:t1:b2"]), 2_000),
  ).toEqual([]);
});

it("an answered line names the question by its title, else its text on one short line", () => {
  const entry = (extra: object): BoardEntry => ({
    id: "b4",
    author: { kind: "coordinator" },
    body: {
      kind: "question",
      to: { kind: "person" },
      text: `Backend is not there.\n\n${"Long context. ".repeat(20)}`,
      ...extra,
    },
  });
  expect(askedLine(entry({ title: "Build ahead of the backend?" }))).toBe("Build ahead of the backend?");
  const line = askedLine(entry({}));
  expect(line.length).toBe(120);
  expect(line.startsWith("Backend is not there. Long context.")).toBe(true);
  expect(line.endsWith("…")).toBe(true);
});
