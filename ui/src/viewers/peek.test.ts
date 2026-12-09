import { expect, it } from "vitest";
import { Workspace } from "../shell/workspace.svelte";
import { peeking, peeks, videoOf } from "./peek.svelte";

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

it("plays any video linked in a conversation from its file, read in parts", async () => {
  const calls: unknown[] = [];
  const transport = {
    call: (request: unknown) => {
      calls.push(request);
      return Promise.resolve({ type: "file_part", data: { size: 3, mime: "video/mp4", base64: "AAA" } });
    },
  } as never;
  const read = () => Promise.reject(new Error("unused"));
  expect(videoOf({ path: "notes.md", line: null, read }, transport, "p1")).toBeUndefined();
  await videoOf({ path: "demo/clip.MP4", line: null, read }, transport, "p1")?.(0);
  const outside = { open: () => Promise.resolve(), reveal: () => Promise.resolve() };
  await videoOf({ path: "/tmp/x/run.webm", line: null, read, outside }, transport, null)?.(4);
  expect(calls).toEqual([
    { method: "fs.read_part", params: { project: "p1", path: "demo/clip.MP4", offset: 0 } },
    { method: "fs.read_part", params: { path: "/tmp/x/run.webm", offset: 4 } },
  ]);
  // Without a project a project's video has nothing to read it from.
  expect(videoOf({ path: "clip.mp4", line: null, read }, transport, null)).toBeUndefined();
});
