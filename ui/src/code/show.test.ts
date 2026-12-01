import { afterEach, expect, it } from "vitest";
import { sheetKey, sheetMemory } from "../sheet/memory.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { showBoard, showCode, shownView } from "./show";

afterEach(() => {
  sheetMemory.set(sheetKey({ kind: "code" }), { wide: false });
  sheetMemory.set("task:s1", { wide: false });
});

it("shows Code beside the board or over the whole window, keeps the last choice, and Board puts it away", () => {
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  expect(shownView(workspace)).toBe("board");
  showCode(workspace, undefined, false);
  expect(shownView(workspace)).toBe("both");
  showCode(workspace, undefined, true);
  expect(shownView(workspace)).toBe("code");
  showBoard(workspace);
  expect(workspace.place.sheet).toBeNull();
  // A command that shows files opens Code as last chosen.
  showCode(workspace, "search");
  expect(shownView(workspace)).toBe("code");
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
