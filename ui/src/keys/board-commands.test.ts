import { afterEach, expect, it, vi } from "vitest";
import { Workspace } from "../shell/workspace.svelte";
import { BOARD_COMMANDS, type BoardCommandId, escapeInnermost, registerBoardCommand } from "./board-commands";
import { listCommands, registerCommand } from "./commands";
import { installKeybindings } from "./keybindings";

const cleanups: (() => void)[] = [];
afterEach(() => {
  for (const cleanup of cleanups.splice(0)) cleanup();
});

const keydown = (init: KeyboardEventInit) =>
  document.body.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }));

it("binds the board's commands by physical key, with stand-ins in a browser tab", () => {
  const ran = vi.fn();
  const ids = Object.keys(BOARD_COMMANDS) as BoardCommandId[];
  for (const id of ids) cleanups.push(registerBoardCommand(id, () => ran(id)));
  expect(listCommands().map((c) => [c.id, c.keys])).toEqual([
    ["review.ask", undefined],
    ["side.tabs", undefined],
    ["sheet.close", undefined],
    ["review.discard", undefined],
    ["side.expand", "Mod+Shift+Enter"],
    ["go.back", "Mod+["],
    ["go.forward", "Mod+]"],
    ["review.keep", "Mod+Shift+K"],
    ["needs.next_part", "Alt+J"],
    ["review.next_file", "Alt+ArrowDown"],
    ["needs.next", "Mod+J"],
    ["review.prev_file", "Alt+ArrowUp"],
    ["review.show_changes", "Mod+Shift+D"],
    ["layout.centre", "Mod+Shift+C"],
    ["side.toggle", "Alt+Mod+B"],
    ["layout.list", "Mod+B"],
  ]);

  // The desktop window on a Mac, Ukrainian layout: the letters are not Latin.
  const uninstall = installKeybindings(window, true, false);
  keydown({ key: "\u043e", code: "KeyJ", metaKey: true });
  keydown({ key: "\u2206", code: "KeyJ", altKey: true });
  keydown({ key: "\u041b", code: "KeyK", metaKey: true, shiftKey: true });
  keydown({ key: "\u0412", code: "KeyD", metaKey: true, shiftKey: true });
  keydown({ key: "ArrowDown", code: "ArrowDown", altKey: true });
  keydown({ key: "ArrowUp", code: "ArrowUp", altKey: true });
  keydown({ key: "\u0445", code: "BracketLeft", metaKey: true });
  keydown({ key: "\u0438", code: "KeyB", metaKey: true });
  // Not Keep: no bare letters, and Mod+K is the palette's.
  keydown({ key: "k", code: "KeyK" });
  keydown({ key: "k", code: "KeyK", metaKey: true });
  expect(ran.mock.calls.flat()).toEqual([
    "needs.next",
    "needs.next_part",
    "review.keep",
    "review.show_changes",
    "review.next_file",
    "review.prev_file",
    "go.back",
    "layout.list",
  ]);
  uninstall();

  // A browser tab keeps Ctrl+J; on a Mac, Option+J types a character and Option+N is a dead key.
  ran.mockClear();
  cleanups.push(registerCommand({ id: "t.new", title: "New task", keys: "Mod+N", run: () => ran("new") }));
  cleanups.push(installKeybindings(window, true, true));
  keydown({ key: "j", code: "KeyJ", metaKey: true });
  keydown({ key: "\u2206", code: "KeyJ", altKey: true });
  keydown({ key: "Dead", code: "KeyN", altKey: true });
  keydown({ key: "J", code: "KeyJ", altKey: true, shiftKey: true });
  expect(ran.mock.calls.flat()).toEqual(["needs.next", "new", "needs.next_part"]);
});

it("Esc closes the Coordinator box first, then a widened side, then the side", () => {
  const workspace = new Workspace();
  workspace.openTask("s1");
  workspace.setSide({ open: true, width: "full" });
  let box = true;
  const closeBox = () => {
    const was = box;
    box = false;
    return was;
  };
  const steps = [1, 2, 3, 4].map(() => {
    escapeInnermost(workspace, closeBox);
    return [box, workspace.side.open, workspace.side.width];
  });
  expect(steps).toEqual([
    [false, true, "full"],
    [false, true, "side"],
    [false, false, "side"],
    [false, false, "side"],
  ]);
  expect(escapeInnermost(workspace)).toBe(false);
});
