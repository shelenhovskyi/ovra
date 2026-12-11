import { expect, it } from "vitest";
import type { Need } from "../needs/queue";
import { homeRows, workLine } from "./home-rows";

const need = (kind: Need["kind"], lead: string, key = `${kind}:${lead}`): Need =>
  ({ kind, lead, session: lead, key }) as Need;

it("lists each waiting task once, its asks before results, and the Coordinators' proposals after the asks", () => {
  // A task that asks and also has a result counts as asking: its first entry in walk order decides.
  const list = [need("approval", "a"), need("question", "a", "q2"), need("question", "b"), need("review", "c")];
  const rows = homeRows(list, (n) => (n.lead === "b" ? "p2" : "p1"), [{ project: "p3", proposals: ["Add a cache"] }]);
  expect(rows.asks.map((r) => [r.key, r.project])).toEqual([
    ["approval:a", "p1"],
    ["question:b", "p2"],
    ["proposal:p3:0", "p3"],
  ]);
  expect(rows.asks[2]?.text).toBe("Add a cache");
  expect(rows.ready.map((n) => n.lead)).toEqual(["c"]);
});

it("says the work going on in one line, and nothing when none works", () => {
  expect(workLine([2, 0, 3])).toBe("5 agents working in 2 projects");
  expect(workLine([1])).toBe("1 agent working in 1 project");
  expect(workLine([0, 0])).toBe("");
});
