import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import { installAppUndo } from "../keys/edit-keys";
import { undoLast } from "./app-undo";
import UndoLine from "./UndoLine.svelte";

const cleanups: (() => void)[] = [];
afterEach(() => {
  for (const off of cleanups.splice(0)) off();
  document.body.replaceChildren();
});

function ctrlZ(at: Element = document.body): KeyboardEvent {
  const event = new KeyboardEvent("keydown", {
    key: "z",
    code: "KeyZ",
    ctrlKey: true,
    bubbles: true,
    cancelable: true,
  });
  at.dispatchEvent(event);
  return event;
}

it("Ctrl+Z outside a text field takes back the step of the Undo line on screen, while it shows", () => {
  const target = document.createElement("div");
  const field = document.createElement("textarea");
  document.body.append(target, field);
  cleanups.push(installAppUndo(window, () => undoLast(document), false));
  const onundo = vi.fn();
  const line = mount(UndoLine, { target, props: { text: "Archived “Notes”.", onundo } });
  flushSync();

  // In a text field the key keeps its own meaning.
  field.focus();
  expect(ctrlZ(field).defaultPrevented).toBe(false);
  expect(onundo).not.toHaveBeenCalled();

  field.blur();
  expect(ctrlZ().defaultPrevented).toBe(true);
  expect(onundo).toHaveBeenCalledOnce();

  // Gone with its line: the key is the system's again.
  unmount(line);
  expect(ctrlZ().defaultPrevented).toBe(false);
  expect(onundo).toHaveBeenCalledOnce();
});
