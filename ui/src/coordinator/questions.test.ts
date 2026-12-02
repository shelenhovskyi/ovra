import { expect, it } from "vitest";
import type { BoardEntry } from "../lib/protocol";
import type { Need } from "../needs/queue";
import { groups, toSend } from "./questions";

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
  // Send posts the shown option's words; a question without one is answered in words, in its task.
  expect(toSend(drawn)).toEqual([
    { task: "t1", question: "b1", text: "Drop" },
    { task: "t2", question: "b4", text: "Light" },
  ]);
});
