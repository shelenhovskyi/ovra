import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import ContextMenu from "./ContextMenu.svelte";
import { closeContextMenu, openContextMenu } from "./context-menu.svelte";

let app: Record<string, unknown> | undefined;

afterEach(() => {
  closeContextMenu(false);
  if (app) unmount(app);
  document.body.replaceChildren();
});

it("an open menu made from a function follows what it returns", () => {
  app = mount(ContextMenu, { target: document.body });
  const state = $state({ kept: false });
  const undo = vi.fn();
  openContextMenu({ x: 0, y: 0 }, () => [
    state.kept && { label: "Undo", run: undo },
    state.kept && "separator",
    { label: "Details", run: vi.fn() },
  ]);
  flushSync();
  const labels = () => [...document.querySelectorAll("[role=menuitem]")].map((item) => item.textContent?.trim());
  expect(labels()).toEqual(["Details"]);

  // The Keep lands while the menu is open: Undo turns up in it.
  state.kept = true;
  flushSync();
  expect(labels()).toEqual(["Undo", "Details"]);
  document.querySelector<HTMLButtonElement>("[role=menuitem]")?.click();
  expect(undo).toHaveBeenCalledOnce();
});

it("an item the list drops takes its button with it: what was under the pointer never turns into another item", () => {
  app = mount(ContextMenu, { target: document.body });
  const state = $state({ kept: true });
  const access = vi.fn();
  openContextMenu({ x: 0, y: 0 }, () => [
    state.kept && { label: "Undo Keep", run: vi.fn() },
    { label: "Access", run: access },
  ]);
  flushSync();
  const undo = document.querySelector<HTMLButtonElement>("[role=menuitem]");
  expect(undo?.textContent?.trim()).toBe("Undo Keep");

  state.kept = false;
  flushSync();
  expect(undo?.isConnected).toBe(false);
  undo?.click();
  expect(access).not.toHaveBeenCalled();
});
