import { describe, expect, test } from "vitest";
import { groupView, Workspace } from "./workspace.svelte";

describe("editor groups in the workspace", () => {
  test("openPath and mode are the focused group's; focusing swaps them", () => {
    const workspace = new Workspace();
    workspace.openFile("a.ts", "edit");
    workspace.split({ openPath: "a.ts", mode: "view" });
    expect([workspace.group, workspace.openPath, workspace.mode]).toEqual([1, "a.ts", "view"]);
    workspace.openFile("b.ts");
    workspace.focusGroup(0);
    expect([workspace.group, workspace.openPath, workspace.mode]).toEqual([0, "a.ts", "edit"]);
    expect(workspace.other).toEqual({ openPath: "b.ts", mode: "view" });
    // A third split only moves focus.
    workspace.split({ openPath: "c.ts", mode: "view" });
    expect(workspace.other).toEqual({ openPath: "b.ts", mode: "view" });
  });

  test("closing a group leaves the other as group 0, focused", () => {
    const workspace = new Workspace();
    workspace.openFile("a.ts");
    workspace.split({ openPath: "b.ts", mode: "edit" });
    workspace.closeGroup(1);
    expect([workspace.group, workspace.openPath, workspace.mode, workspace.other]).toEqual([0, "a.ts", "view", null]);
    workspace.split({ openPath: "b.ts", mode: "edit" });
    workspace.closeGroup(0);
    expect([workspace.group, workspace.openPath, workspace.mode, workspace.other]).toEqual([0, "b.ts", "edit", null]);
  });

  test("a group's view reads and writes that group, and opening there focuses it", () => {
    const workspace = new Workspace();
    workspace.openFile("a.ts");
    workspace.split({ openPath: "b.ts", mode: "view" });
    const left = groupView(workspace, 0);
    const right = groupView(workspace, 1);
    expect([left.openPath, right.openPath, left.focused, right.focused]).toEqual(["a.ts", "b.ts", false, true]);
    left.mode = "edit";
    expect([workspace.other?.mode, workspace.mode]).toEqual(["edit", "view"]);
    left.openFile("c.ts", "view");
    expect([workspace.group, workspace.openPath, right.openPath, left.openPath]).toEqual([0, "c.ts", "b.ts", "c.ts"]);
    // Everything else is the workspace's own.
    right.sidebar = "git";
    expect(workspace.sidebar).toBe("git");
  });
});

describe("the sheet over the board", () => {
  test("a sheet opens, replaces another and closes to the board", () => {
    const workspace = new Workspace();
    expect([workspace.place, workspace.back]).toEqual([{ sheet: null, settings: null }, null]);
    workspace.openSheet({ kind: "task", session: "s1", tab: "conversation" });
    workspace.openSheet({ kind: "task", session: "s2", tab: "review", part: "s3" });
    expect(workspace.place.sheet).toEqual({ kind: "task", session: "s2", tab: "review", part: "s3" });
    workspace.openSheet({ kind: "view", name: "audit" });
    expect([workspace.place.sheet, workspace.back]).toEqual([{ kind: "view", name: "audit" }, null]);
    // Settings lies over a sheet without closing it.
    workspace.place.settings = "access";
    workspace.closeSheet();
    expect(workspace.place).toEqual({ sheet: null, settings: "access" });
  });

  test("Code opened from a task goes back to that task, once", () => {
    const workspace = new Workspace();
    const task = { kind: "task", session: "s1", tab: "review" } as const;
    workspace.openSheet(task);
    workspace.openSheet({ kind: "code" });
    workspace.openSheet({ kind: "code" });
    expect([workspace.place.sheet, workspace.back]).toEqual([{ kind: "code" }, task]);
    workspace.closeSheet();
    expect([workspace.place.sheet, workspace.back]).toEqual([task, null]);
    workspace.closeSheet();
    expect(workspace.place.sheet).toBeNull();
    // From the board, Code closes to the board; another sheet over Code drops the way back.
    workspace.openSheet({ kind: "code" });
    workspace.closeSheet();
    expect(workspace.place.sheet).toBeNull();
    workspace.openSheet(task);
    workspace.openSheet({ kind: "code" });
    groupView(workspace, 0).openSheet({ kind: "earlier" });
    workspace.closeSheet();
    expect([workspace.place.sheet, workspace.back]).toEqual([null, null]);
  });
});

describe("the list layout's place", () => {
  test("opens on the Coordinator with the side closed; one side for the whole window", () => {
    const workspace = new Workspace();
    expect([workspace.selected, workspace.side.open]).toEqual(["coordinator", false]);
    workspace.openTask("s1");
    workspace.toggleSide("files");
    expect(workspace.side).toEqual({ open: true, tab: "files", scope: "task", width: "side" });
    // Another tab on an open side moves to it; the same tab closes it.
    workspace.toggleSide("changes");
    expect([workspace.side.open, workspace.side.tab]).toEqual([true, "changes"]);
    // Another task and the Coordinator show the same side, as it was left.
    workspace.openTask("s2");
    expect([workspace.side.open, workspace.side.tab]).toEqual([true, "changes"]);
    workspace.openCoordinator();
    expect(workspace.selected).toBe("coordinator");
    expect(workspace.side.open).toBe(true);
    workspace.toggleSide("changes");
    workspace.openTask("s1");
    expect([workspace.side.open, workspace.side.tab]).toEqual([false, "changes"]);
  });

  test("Esc narrows a widened side first, then closes it", () => {
    const workspace = new Workspace();
    workspace.openTask("s1");
    expect(workspace.stepBackSide()).toBe(false);
    workspace.setSide({ open: true, width: "full" });
    expect(workspace.stepBackSide()).toBe(true);
    expect([workspace.side.open, workspace.side.width]).toEqual([true, "side"]);
    workspace.stepBackSide();
    expect(workspace.side.open).toBe(false);
  });
});

describe("the list layout's centre", () => {
  test("picking a task or the Coordinator puts a sheet over the centre away", () => {
    const workspace = new Workspace();
    workspace.openSheet({ kind: "earlier" });
    workspace.openCoordinator();
    expect(workspace.place.sheet).toBeNull();
    workspace.openSheet({ kind: "view", name: "audit" });
    workspace.openTask("s1");
    expect([workspace.place.sheet, workspace.selected]).toEqual([null, "s1"]);
  });
});
