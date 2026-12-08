import { expect, it } from "vitest";
import type { CoreEvent } from "../lib/protocol";
import { Workspace } from "../shell/workspace.svelte";
import {
  openInPreview,
  PROJECT,
  previewWish,
  shownPage,
  shownProjectPage,
  shownServer,
  takePage,
  takeWish,
  wantPreview,
} from "./preview-wish.svelte";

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

it("opens an agent's page beside its task or a part of it once, and a person's page from any panel", () => {
  const page = (session: string, path = "site/index.html"): CoreEvent => ({
    type: "orchestration.show",
    data: { project: "p1", target: { kind: "page", path, session } },
  });
  expect(shownPage(page("w9"), "p1", ["t1", "w1"], closed)).toBeNull();
  expect(shownPage(page("w1", ".git/x.html"), "p1", ["t1", "w1"], closed)).toBeNull();
  expect(shownPage(page("w1"), "p1", ["t1", "w1"], closed)).toEqual({
    open: true,
    tab: "preview",
    scope: "task",
    width: "side",
  });
  expect(takePage("w1")).toBeNull();
  expect(takePage("t1")).toEqual({ path: "site/index.html", work_dir: "w1" });
  expect(shownPage(page("w1"), "p1", ["t1", "w1"], closed)).toBeNull();

  const workspace = new Workspace();
  openInPreview(workspace, "t3", "a.html");
  expect([workspace.selected, workspace.side.open, workspace.side.tab, workspace.side.scope]).toEqual([
    "t3",
    true,
    "preview",
    "task",
  ]);
  expect(takePage("t3")).toEqual({ path: "a.html", work_dir: null });
  openInPreview(workspace, null, "docs/b.htm");
  expect(workspace.side.scope).toBe("project");
  expect(takePage(PROJECT)).toEqual({ path: "docs/b.htm", work_dir: null });
});

it("shows the Coordinator's page in the project's Preview while the person looks at its conversation", () => {
  const page = (path = "slides/variant-1.html", project = "p1"): CoreEvent => ({
    type: "orchestration.show",
    data: { project, target: { kind: "project_page", path } },
  });
  expect(shownProjectPage(page(), "p1", "t1")).toBeNull();
  expect(shownProjectPage(page(undefined, "p2"), "p1", "coordinator")).toBeNull();
  expect(shownProjectPage(page("notes.md"), "p1", "coordinator")).toBeNull();
  expect(takePage(PROJECT)).toBeNull();
  // Asked for in words, so an open side turns to it too.
  expect(shownProjectPage(page(), "p1", "coordinator")).toEqual({
    open: true,
    tab: "preview",
    scope: "project",
    width: "side",
  });
  expect(takePage(PROJECT)).toEqual({ path: "slides/variant-1.html", work_dir: null });
});
