import { expect, it } from "vitest";
import type { Group, Project, SessionInfo } from "../lib/protocol";
import type { Arranged } from "../shell/project-groups.svelte";
import { blockKey, keepOrder, latestWork, sortBlocks } from "./sort";

const project = (id: string, name = id) => ({ id, name, root: `/p/${id}` }) as Project;
const alone = (id: string, name = id): Arranged => ({ kind: "project", project: project(id, name) });
const group = (id: string, name: string, ids: string[]): Arranged => ({
  kind: "group",
  group: { id, name, projects: ids } as Group,
  projects: ids.map((p) => project(p)),
});

const items = [alone("p1", "web"), group("g1", "Apps", ["p2", "p3"]), alone("p4", "api 10"), alone("p5", "api 9")];
const keys = (list: Arranged[]) => list.map(blockKey);

it("orders blocks by name, a group by its own name, numbers as numbers", () => {
  expect(keys(sortBlocks(items, "name", () => 0))).toEqual(["p5", "p4", "g1", "p1"]);
  expect(sortBlocks(items, "manual", () => 0)).toBe(items);
});

it("orders blocks by their newest work, a group by its newest project; ties keep the manual order", () => {
  const at: Record<string, number> = { p1: 5, p3: 9, p5: 5 };
  expect(keys(sortBlocks(items, "recent", (id) => at[id] ?? 0))).toEqual(["g1", "p1", "p5", "p4"]);
});

it("reads the newest status change or start of each project's tasks", () => {
  const s = (project: string, since?: number, started?: number) =>
    ({ project, status_since_ms: since, started_ms: started }) as SessionInfo;
  expect(latestWork([s("a", 3), s("a", undefined, 7), s("b"), s("c", 2, 9)])).toEqual(
    new Map([
      ["a", 7],
      ["c", 2],
    ]),
  );
});

it("keeps drawn blocks in place, a new one last", () => {
  const shown = ["p4", "p1", "g1"];
  expect(keys(keepOrder(items, shown))).toEqual(["p4", "p1", "g1", "p5"]);
});
