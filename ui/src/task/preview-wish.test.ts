import { expect, it } from "vitest";
import type { CoreEvent } from "../lib/protocol";
import { previewWish, shownServer, takeWish, wantPreview } from "./preview-wish.svelte";

const show = (session: string, project = "p1"): CoreEvent => ({
  type: "orchestration.show",
  data: { project, target: { kind: "server", id: "srv1", session } },
});

it("opens an agent's server beside its task only while the person looks at that task, and is taken once", () => {
  expect(shownServer(show("t1", "p2"), "p1", "t1")).toBeNull();
  expect(shownServer(show("t2"), "p1", "t1")).toBeNull();
  expect(shownServer(show("t1"), "p1", "coordinator")).toBeNull();
  const file: CoreEvent = {
    type: "orchestration.show",
    data: { project: "p1", target: { kind: "file", path: "a.ts", line: null } },
  };
  expect(shownServer(file, "p1", "t1")).toBeNull();
  expect(previewWish.session).toBeNull();

  expect(shownServer(show("t1"), "p1", "t1")).toEqual({
    open: true,
    tab: "preview",
    scope: "task",
  });
  expect(takeWish("t2")).toBeUndefined();
  expect(takeWish("t1")).toBe("srv1");
  expect(takeWish("t1")).toBeUndefined();
  wantPreview("t1", null);
  expect(takeWish("t1")).toBeNull();
});
