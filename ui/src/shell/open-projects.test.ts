import { describe, expect, it } from "vitest";
import type { Project } from "../lib/protocol";
import { FakeCore } from "../tree/fake-core";
import { OpenProjects, projectMark, projectTitle } from "./open-projects.svelte";

const project = (id: string, name = id): Project => ({
  id,
  name,
  root: `/w/${name}`,
  last_opened_ms: null,
  trusted: false,
});
const shop = project("p1", "shop");
const ios = project("p2", "spark-ios");
const aidt = project("p3", "ai-dev-process-template");

function memoryStorage(): Storage {
  const items = new Map<string, string>();
  return {
    get length() {
      return items.size;
    },
    clear: () => items.clear(),
    getItem: (key) => items.get(key) ?? null,
    key: (index) => [...items.keys()][index] ?? null,
    removeItem: (key) => void items.delete(key),
    setItem: (key, value) => void items.set(key, value),
  };
}

describe("open projects", () => {
  it("joins in the order opened, once each", () => {
    const open = new OpenProjects(memoryStorage());
    open.join(shop);
    open.join(ios);
    open.join({ ...shop, trusted: true });
    expect(open.list.map((p) => p.name)).toEqual(["shop", "spark-ios"]);
    expect(open.list[0]?.trusted).toBe(true);
  });

  it("closing gives the next block, else the one before, else none", () => {
    const open = new OpenProjects(memoryStorage());
    for (const p of [shop, ios, aidt]) open.join(p);
    expect(open.close("p2")?.id).toBe("p3");
    expect(open.close("p3")?.id).toBe("p1");
    expect(open.close("p1")).toBeNull();
  });

  it("restores the blocks and folds after a reload, leaving out projects the core forgot", async () => {
    const store = memoryStorage();
    const before = new OpenProjects(store);
    for (const p of [shop, ios, aidt]) before.join(p);
    before.fold("p2");
    const after = new OpenProjects(store);
    after.join(aidt);
    await after.restore(new FakeCore(undefined, [shop, aidt]));
    expect(after.list.map((p) => p.id)).toEqual(["p1", "p3"]);
    expect(after.isFolded("p2")).toBe(true);
  });

  it("works without storage", async () => {
    const open = new OpenProjects(null);
    open.join(shop);
    open.fold("p1");
    await open.restore(new FakeCore(undefined, [shop]));
    expect(open.list).toEqual([shop]);
    expect(open.isFolded("p1")).toBe(true);
  });

  it("gives open projects different colours, kept after a reload", () => {
    const store = memoryStorage();
    const open = new OpenProjects(store);
    for (const p of [shop, ios, aidt]) open.join(p);
    const hues = [shop, ios, aidt].map((p) => open.hue(p.id));
    expect(new Set(hues).size).toBe(3);
    expect(new OpenProjects(store).hue("p2")).toBe(hues[1]);
  });
});

describe("project mark", () => {
  it("takes two words' first letters, else two letters", () => {
    expect(projectMark("shop")).toBe("SH");
    expect(projectMark("spark-ios")).toBe("SI");
    expect(projectMark("ai-dev-process-template")).toBe("AD");
    expect(projectMark("x")).toBe("X");
    expect(projectMark("")).toBe("?");
  });
});

describe("project title", () => {
  it("names the repository a project sits in before it, when there is one", () => {
    expect(projectTitle({ name: "ios", parent: "tgym" })).toBe("tgym / ios");
    expect(projectTitle({ name: "ovra" })).toBe("ovra");
  });
});
