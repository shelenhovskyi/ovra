import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { agentAsks } from "../agents/context.svelte";
import { editorMenu } from "../editor/context-menu";
import type { Request } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import type { MenuEntry, MenuItem } from "../menu/context-menu.svelte";
import { Workspace } from "../shell/workspace.svelte";
import type { FileActions } from "../tree/actions.svelte";
import { selectionMenu } from "../tree/menu";
import TestHost from "./TestHost.svelte";
import { askInThisTask, askInto, overTask, takeAsks } from "./task-asks.svelte";
import { followTaskLink, taskFiles, taskLink } from "./task-links";

globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};

const label = (entries: MenuEntry[], text: string) =>
  entries.find((e): e is MenuItem => typeof e === "object" && !!e && e.label === text);

it("sends a link in an answer to the task's Code tab, the Code sheet over the task, or the browser", () => {
  const changed = [
    { path: "src/a.ts", session: "s1", kept: false },
    { path: "src/c.md", session: "s2", kept: false },
    { path: "kept.md", session: "s2", kept: true },
  ];
  expect(taskLink("src/a.ts", "/p", "/copy", changed)).toEqual({ kind: "changed", path: "src/a.ts", session: "s1" });
  // An absolute path in the task's copy is its project-relative path.
  expect(taskLink("/copy/src/a.ts:3", "/p", "/copy", changed)).toEqual({
    kind: "changed",
    path: "src/a.ts",
    session: "s1",
  });
  // A file a part changed opens in the part's copy; one already kept is the project's own file.
  expect(taskLink("src/c.md", "/p", "/copy", changed)).toEqual({ kind: "changed", path: "src/c.md", session: "s2" });
  expect(taskLink("kept.md", "/p", "/copy", changed)).toEqual({ kind: "project", path: "kept.md", line: null });
  expect(taskLink("src/b.ts#L7", "/p", "/copy", changed)).toEqual({ kind: "project", path: "src/b.ts", line: 7 });
  expect(taskLink("/p/src/b.ts", "/p", "/copy", changed)).toEqual({ kind: "project", path: "src/b.ts", line: null });
  expect(taskLink("/tmp/qa.md", "/p", "/copy", changed)).toEqual({ kind: "outside", path: "/tmp/qa.md", line: null });
  expect(taskLink("https://example.com/x", "/p", "/copy", changed)).toEqual({
    kind: "web",
    url: "https://example.com/x",
  });

  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/p", last_opened_ms: null, trusted: false };
  workspace.openSheet({ kind: "task", session: "s1", tab: "conversation" });
  followTaskLink(workspace, "s1", { kind: "changed", path: "src/a.ts", session: "s1" }, () => {});
  expect(workspace.place.sheet).toEqual({ kind: "task", session: "s1", tab: "code" });
  expect(taskFiles.get("s1")).toBe("src/a.ts");
  followTaskLink(workspace, "s1", { kind: "changed", path: "src/c.md", session: "s2" }, () => {});
  expect(workspace.place.sheet).toEqual({ kind: "task", session: "s1", tab: "code", part: "s2" });
  expect(taskFiles.get("s2")).toBe("src/c.md");

  followTaskLink(workspace, "s1", { kind: "project", path: "src/b.ts", line: 7 }, () => {});
  expect(workspace.place.sheet).toEqual({ kind: "code" });
  expect(workspace.openPath).toBe("src/b.ts");
  expect(workspace.reveal).toEqual({ path: "src/b.ts", line: 7, from: 0, to: 0 });
  workspace.closeSheet();
  expect(workspace.place.sheet).toEqual({ kind: "task", session: "s1", tab: "code", part: "s2" });

  const urls: string[] = [];
  followTaskLink(workspace, "s1", { kind: "web", url: "https://example.com" }, (url) => urls.push(url));
  expect(urls).toEqual(["https://example.com"]);
});

it("hands an ask to the task under the Code sheet only while one is under it", () => {
  const view = new EditorView({
    state: EditorState.create({ doc: "let a = 1;\nlet b = 2;", selection: { anchor: 0, head: 10 } }),
  });
  expect(overTask()).toBe(false);
  expect(label(editorMenu(view, "/p", "a.ts"), "Ask in this task")).toBeUndefined();
  expect(askInThisTask({ kind: "file", path: "a.ts" })).toBe(false);
  const asked: string[] = [];
  const off = askInto((what) => asked.push(what.kind === "selection" ? what.text : what.kind));
  expect(overTask()).toBe(true);
  // The editor's menu asks about the selection in the task under the sheet.
  label(editorMenu(view, "/p", "a.ts"), "Ask in this task")?.run();
  off();
  expect(overTask()).toBe(false);
  expect(asked).toEqual(["let a = 1;"]);
  view.destroy();
});

let app: Record<string, unknown> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
});

it("over a task, the tree mentions files in that task and the sheet goes back to its conversation", () => {
  const transport: Transport = {
    call: ((request: Request) =>
      Promise.reject(new CoreError({ code: "not_found", message: request.method }))) as Transport["call"],
    onEvent: () => () => {},
  };
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/p", last_opened_ms: null, trusted: false };
  workspace.openSheet({ kind: "task", session: "s1", tab: "code" });
  const target = document.createElement("div");
  document.body.replaceChildren(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  const actions = { clip: null } as unknown as FileActions;
  const menu = () => selectionMenu(actions, ["a.ts", "lib"], (path) => path === "lib");

  // Not over a task: the rows go to a new task, as before.
  expect(label(menu(), "Mention in this task")).toBeUndefined();
  workspace.openSheet({ kind: "code" });
  flushSync();
  agentAsks.waiting = [];
  label(menu(), "Mention in this task")?.run();
  expect(agentAsks.waiting).toEqual([]);
  expect(takeAsks("s1")).toEqual([
    { kind: "file", path: "a.ts" },
    { kind: "folder", path: "lib" },
  ]);
  // Taken once: the composer does not get them twice.
  expect(takeAsks("s1")).toEqual([]);
  expect(workspace.place.sheet).toEqual({ kind: "task", session: "s1", tab: "conversation" });
  flushSync();
  expect(overTask()).toBe(false);
});
