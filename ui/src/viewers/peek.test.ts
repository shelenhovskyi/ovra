import { expect, it } from "vitest";
import { Workspace } from "../shell/workspace.svelte";
import { peeking, peeks } from "./peek.svelte";

it("looks at a file over the conversation only while the side is closed, and Open beside hands it on", () => {
  const workspace = new Workspace();
  expect(peeks(workspace)).toBe(true);
  workspace.setSide({ open: true });
  expect(peeks(workspace)).toBe(false);

  const beside: string[] = [];
  const read = () => Promise.reject(new Error("unused"));
  peeking.show({ path: "a.md", line: null, read, beside: () => beside.push("a.md") });
  expect(peeking.shown?.path).toBe("a.md");
  peeking.close();
  expect(peeking.shown).toBeNull();
  expect(beside).toEqual([]);

  peeking.show({ path: "b.ts", line: 3, read, beside: () => beside.push("b.ts") });
  peeking.openBeside();
  expect(peeking.shown).toBeNull();
  expect(beside).toEqual(["b.ts"]);
});

it("pages through a list with ← and →, stopping at either end", () => {
  const read = () => Promise.reject(new Error("unused"));
  const list = ["a.png", "b.png", "c.mp4"].map((path) => ({ path, line: null, read }));
  peeking.showAll(list, 1);
  expect(peeking.shown?.path).toBe("b.png");
  peeking.move(1);
  peeking.move(1);
  expect(peeking.shown?.path).toBe("c.mp4");
  peeking.move(-1);
  peeking.move(-1);
  peeking.move(-1);
  expect([peeking.shown?.path, peeking.at]).toEqual(["a.png", 0]);
  peeking.close();
  expect(peeking.shown).toBeNull();
});
