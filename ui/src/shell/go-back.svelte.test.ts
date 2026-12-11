import { flushSync } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { registerNavigation } from "../editor/navigation.svelte";
import { installKeybindings } from "../keys/keybindings";
import type { Project } from "../lib/protocol";
import { registerGoBack } from "./go-back.svelte";
import { Workspace } from "./workspace.svelte";

const cleanups: (() => void)[] = [];
afterEach(() => {
  for (const cleanup of cleanups.splice(0)) cleanup();
  document.body.replaceChildren();
});

const project = (id: string): Project => ({ id, name: id, root: `/${id}`, last_opened_ms: null, trusted: false });

/** Lets the history note the place and a move settle. */
async function settle(): Promise<void> {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await new Promise((resolve) => setTimeout(resolve));
  }
}

function setup(gone: string[] = []) {
  const workspace = new Workspace();
  workspace.project = project("p");
  const showProject = vi.fn(async (id: string, arrive: () => void) => {
    workspace.project = project(id);
    arrive();
  });
  cleanups.push(
    registerGoBack(workspace, { shows: (view) => !gone.includes(view.selected), showProject }),
    installKeybindings(window, false, false),
  );
  return { workspace, showProject };
}

const key = (code: string) =>
  document.body.dispatchEvent(
    new KeyboardEvent("keydown", {
      key: code === "BracketLeft" ? "[" : "]",
      code,
      ctrlKey: true,
      bubbles: true,
      cancelable: true,
    }),
  );

function mouse(button: number, on: Element = document.body): boolean {
  const down = new MouseEvent("mousedown", { button, bubbles: true, cancelable: true });
  const up = new MouseEvent("mouseup", { button, bubbles: true, cancelable: true });
  on.dispatchEvent(down);
  on.dispatchEvent(up);
  return down.defaultPrevented && up.defaultPrevented;
}

describe("Go back and Go forward in the window", () => {
  it("walk the Coordinator, tasks and the side's tab on Mod+[ and Mod+]", async () => {
    const { workspace } = setup();
    await settle();
    workspace.openTask("s1");
    workspace.setSide({ open: true, tab: "files" });
    await settle();
    workspace.openTask("s2");
    workspace.setSide({ open: false });
    await settle();
    key("BracketLeft");
    await settle();
    expect(workspace.selected).toBe("s1");
    expect(workspace.side).toMatchObject({ open: true, tab: "files" });
    key("BracketLeft");
    await settle();
    expect(workspace.selected).toBe("coordinator");
    expect(workspace.side.open).toBe(false);
    key("BracketRight");
    await settle();
    expect(workspace.selected).toBe("s1");
  });

  it("go on the mouse's side buttons, over the open file through its own places", async () => {
    const { workspace } = setup(["gone"]);
    cleanups.push(registerNavigation(workspace));
    await settle();
    workspace.openTask("gone");
    await settle();
    workspace.openTask("s1");
    await settle();
    expect(mouse(3)).toBe(true);
    await settle();
    // The archived task is passed over.
    expect(workspace.selected).toBe("coordinator");
    expect(mouse(4)).toBe(true);
    await settle();
    expect(workspace.selected).toBe("s1");
    expect(mouse(0)).toBe(false);

    const file = document.createElement("div");
    file.id = "ovra-tabpanel";
    document.body.append(file);
    workspace.openFile("a.ts");
    await settle();
    workspace.openFile("b.ts");
    await settle();
    mouse(3, file);
    await settle();
    expect(workspace.openPath).toBe("a.ts");
    expect(workspace.selected).toBe("s1");
  });

  it("bring back the project a place was in", async () => {
    const { workspace, showProject } = setup();
    await settle();
    workspace.openTask("s1");
    await settle();
    workspace.project = project("q");
    workspace.openCoordinator();
    await settle();
    key("BracketLeft");
    await settle();
    expect(showProject).toHaveBeenCalledWith("p", expect.any(Function));
    expect(workspace.project?.id).toBe("p");
    expect(workspace.selected).toBe("s1");
  });
});
