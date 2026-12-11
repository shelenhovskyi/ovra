import { describe, expect, it } from "vitest";
import type { Group, Project } from "../lib/protocol";
import { arrange, offer, parentOf } from "./project-groups.svelte";

const p = (id: string, root: string): Project => ({ id, name: id, root, last_opened_ms: null, trusted: false });
const g = (id: string, projects: string[]): Group => ({ id, name: id, projects });

describe("groups of projects", () => {
  it("draws a group where its first open project stands, in the group's order", () => {
    const open = [p("a", "/w/a"), p("b", "/w/b"), p("c", "/w/c"), p("d", "/w/d")];
    const shown = arrange(open, [g("g1", ["d", "b", "x"]), g("g2", ["y"])]);
    expect(
      shown.map((item) =>
        item.kind === "group" ? `${item.group.id}:${item.projects.map((x) => x.id)}` : item.project.id,
      ),
    ).toEqual(["a", "g1:d,b", "c"]);
  });

  it("names a folder's parent on every platform", () => {
    expect(parentOf("/home/ada/spark/app")).toEqual({ path: "/home/ada/spark", name: "spark" });
    expect(parentOf("C:\\code\\spark\\app\\")).toEqual({ path: "C:\\code\\spark", name: "spark" });
    expect(parentOf("C:\\app")).toBeNull();
    expect(parentOf("/app")).toBeNull();
  });

  it("offers open projects of one folder in no group, unless turned down", () => {
    const open = [
      p("a", "/w/spark/a"),
      p("b", "/w/spark/b"),
      p("c", "/w/other/c"),
      p("d", "/w/gym/d"),
      p("e", "/w/gym/e"),
    ];
    expect(offer(open, [], [])).toMatchObject({
      path: "/w/spark",
      name: "spark",
      projects: [{ id: "a" }, { id: "b" }],
    });
    expect(offer(open, [], ["/w/spark"])?.name).toBe("gym");
    // A folder whose open project is in a group already: the others go into that group, even one alone,
    // never into a second group of the same name.
    expect(offer(open, [g("g1", ["a"]), g("g2", ["d"])], [])).toMatchObject({
      path: "/w/spark",
      projects: [{ id: "b" }],
      into: { id: "g1" },
    });
    expect(offer(open, [g("g1", ["a"]), g("g2", ["d"])], ["/w/spark"])).toMatchObject({ into: { id: "g2" } });
    expect(offer(open, [g("g1", ["a", "b"]), g("g2", ["d", "e"])], [])).toBeNull();
  });
});
