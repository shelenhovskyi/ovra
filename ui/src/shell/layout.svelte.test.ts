import { afterEach, expect, it, vi } from "vitest";
import { lastShown, layout, shown, togglePart } from "./layout.svelte";
import { Workspace } from "./workspace.svelte";

afterEach(() => layout.reset());

const parts = (workspace: Workspace) => {
  const now = shown(workspace);
  return [now.list, now.centre, now.side];
};

it("shows or hides each part, keeps the conversation or the side, and remembers what was hidden", () => {
  const workspace = new Workspace();
  expect(parts(workspace)).toEqual([true, true, false]);
  // The conversation can always go: hiding it opens the side.
  expect(lastShown(workspace, "centre")).toBe(false);

  togglePart(workspace, "side");
  expect(parts(workspace)).toEqual([true, true, true]);
  // Hiding the conversation gives its room to the side, beside the list.
  togglePart(workspace, "centre");
  expect(parts(workspace)).toEqual([true, false, true]);
  expect(workspace.side.width).toBe("side");
  expect(JSON.parse(localStorage.getItem("ovra.layout") ?? "{}")).toEqual({ list: true, centre: false });

  // Hiding the list too: the side lies over the whole window, and is the last part, which stays.
  togglePart(workspace, "list");
  expect(parts(workspace)).toEqual([false, false, true]);
  expect(workspace.side.width).toBe("full");
  expect(lastShown(workspace, "side")).toBe(true);
  togglePart(workspace, "side");
  expect(parts(workspace)).toEqual([false, false, true]);

  // From over the window, the list comes back beside the side.
  togglePart(workspace, "list");
  expect(parts(workspace)).toEqual([true, false, true]);
  expect(workspace.side.width).toBe("side");
  // Closing the side brings the conversation back.
  togglePart(workspace, "side");
  expect(parts(workspace)).toEqual([true, true, false]);
  expect(localStorage.getItem("ovra.layout")).toBeNull();
});

it("hiding the conversation with the side closed opens the side, over the window when the list is hidden", () => {
  const workspace = new Workspace();
  togglePart(workspace, "list");
  expect(parts(workspace)).toEqual([false, true, false]);
  togglePart(workspace, "centre");
  expect(parts(workspace)).toEqual([false, false, true]);
  expect(workspace.side.width).toBe("full");
  togglePart(workspace, "centre");
  expect(parts(workspace)).toEqual([false, true, true]);
  expect(workspace.side.width).toBe("side");
});

it("puts focus that hiding a part left on the page on the side's open tab", () => {
  vi.useFakeTimers();
  const workspace = new Workspace();
  togglePart(workspace, "side");
  const side = document.body.appendChild(document.createElement("aside"));
  side.dataset.testid = "side";
  side.innerHTML =
    '<button role="tab" aria-selected="false">Files</button><button role="tab" aria-selected="true">Git</button>';
  (document.activeElement as HTMLElement | null)?.blur();
  togglePart(workspace, "centre");
  vi.runAllTimers();
  expect(document.activeElement?.textContent).toBe("Git");
  side.remove();
  vi.useRealTimers();
});
