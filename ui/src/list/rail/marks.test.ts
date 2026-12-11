import { expect, it } from "vitest";
import type { Group, Project } from "../../lib/protocol";
import type { Need } from "../../needs/queue";
import { markWords, railItems, railMark, railOrder, sumMarks } from "./marks";

const need = (kind: Need["kind"], lead: string): Need =>
  ({ kind, lead, session: lead, key: `${kind}:${lead}` }) as Need;
const project = (id: string, name = id): Project => ({ id, name, root: `/p/${id}` }) as Project;

it("counts only what waits for an answer, once per task; a result is a dot; work says nothing", () => {
  // Two approvals and a question in one task, a question in another, a result in a third.
  const mark = railMark(
    [need("approval", "a"), need("approval", "a"), need("question", "a"), need("failed", "b"), need("review", "c")],
    1,
  );
  expect(mark).toEqual({ waits: 3, ready: true });
  expect(markWords(mark)).toBe("3 need you");
  expect(markWords(railMark([need("review", "c")], 0))).toBe("ready to review");
  // Nothing waits: no mark at all, whatever works.
  expect(railMark([], 0)).toEqual({ waits: 0, ready: false });
  expect(markWords(railMark([], 0))).toBe("");
  expect(sumMarks([railMark([need("question", "a")], 0), railMark([need("review", "b")], 0)])).toEqual({
    waits: 1,
    ready: true,
  });
});

it("keeps groups whole, tucks quiet projects into +N by name, and never tucks the window's own", () => {
  const spark: Group = { id: "g", name: "spark", projects: ["si", "sb"], read_only: [] } as unknown as Group;
  const arranged = [
    { kind: "project" as const, project: project("z", "zeta") },
    { kind: "group" as const, group: spark, projects: [project("si"), project("sb")] },
    { kind: "project" as const, project: project("cf") },
    { kind: "project" as const, project: project("a", "alpha") },
    { kind: "project" as const, project: project("w", "work") },
  ];
  const quiet = new Set(["z", "a", "w", "si", "sb"]);
  const { shown, tucked } = railItems(arranged, (id) => quiet.has(id), "w");
  // The group stays a frame though its projects are quiet; cf works; w is the window's.
  expect(shown.map((i) => (i.kind === "group" ? i.group.name : i.project.id))).toEqual(["spark", "cf", "w"]);
  expect(tucked.map((p) => p.name)).toEqual(["alpha", "zeta"]);
  expect(railOrder(shown).map((p) => p.id)).toEqual(["si", "sb", "cf", "w"]);
});
