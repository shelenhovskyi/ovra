import { afterEach, expect, it } from "vitest";
import { sheetKey, sheetMemory } from "../sheet/memory.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { showBoard, showCode } from "./show";

afterEach(() => {
  sheetMemory.set(sheetKey({ kind: "code" }), { wide: false });
  sheetMemory.set("task:s1", { wide: false });
});

it("shows Code as a page over the whole window, and Board puts it away", () => {
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  showCode(workspace);
  expect(workspace.place.sheet?.kind).toBe("code");
  expect(sheetMemory.of(sheetKey({ kind: "code" })).wide).toBe(true);
  showBoard(workspace);
  expect(workspace.place.sheet).toBeNull();
});

it("Board shows the board beside a task that hid it, and keeps the task open", () => {
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  workspace.openSheet({ kind: "task", session: "s1", tab: "conversation" });
  sheetMemory.set("task:s1", { wide: true });
  showBoard(workspace);
  expect(workspace.place.sheet?.kind).toBe("task");
  expect(sheetMemory.of("task:s1").wide).toBe(false);
});
