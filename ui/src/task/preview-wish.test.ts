import { expect, it } from "vitest";
import type { CoreEvent } from "../lib/protocol";
import { previewWish, shownServer, takeWish, wantPreview } from "./preview-wish.svelte";

const show2 = (): CoreEvent => ({
  type: "orchestration.show",
  data: { project: "p1", target: { kind: "server", id: "srv2", session: "t1" } },
});
const show = (session: string, project = "p1"): CoreEvent => ({
  type: "orchestration.show",
  data: { project, target: { kind: "server", id: "srv-w1", session } },
});

const closed = { open: false, tab: "changes", scope: "project", width: "full" } as const;

it("opens an agent's server beside its task only while the person looks at that task, and is taken once", () => {
  expect(shownServer(show("t1", "p2"), "p1", "t1", closed)).toBeNull();
  expect(shownServer(show("t2"), "p1", "t1", closed)).toBeNull();
  expect(shownServer(show("t1"), "p1", "coordinator", closed)).toBeNull();
  const file: CoreEvent = {
    type: "orchestration.show",
    data: { project: "p1", target: { kind: "file", path: "a.ts", line: null } },
  };
  expect(shownServer(file, "p1", "t1", closed)).toBeNull();
  expect(previewWish.session).toBeNull();

  // A closed side opens beside the conversation, never Full; the same server opens it once.
  expect(shownServer(show("t1"), "p1", "t1", closed)).toEqual({
    open: true,
    tab: "preview",
    scope: "task",
    width: "side",
  });
  expect(takeWish("t2")).toBeUndefined();
  expect(takeWish("t1")).toBe("srv-w1");
  expect(takeWish("t1")).toBeUndefined();
  expect(shownServer(show("t1"), "p1", "t1", closed)).toBeNull();
  // An open side keeps its tab; one on the task's Preview shows the server without moving.
  expect(shownServer(show2(), "p1", "t1", { ...closed, open: true, tab: "terminal" })).toBeNull();
  expect(takeWish("t1")).toBeUndefined();
  expect(shownServer(show2(), "p1", "t1", { ...closed, open: true, tab: "preview", scope: "task" })).toEqual({});
  expect(takeWish("t1")).toBe("srv2");
  wantPreview("t1", null);
  expect(takeWish("t1")).toBeNull();
});
