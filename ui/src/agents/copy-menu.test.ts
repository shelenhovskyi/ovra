import { expect, it } from "vitest";
import { contextMenu } from "../menu/context-menu.svelte";
import { keepFoldUnderSelection, onConversationMenu, selectAllIn } from "./copy-menu";

function labels(): string[] {
  return (contextMenu.open?.entries ?? []).map((e) => (e === "separator" ? "-" : e.label));
}

it("offers Copy and Copy as Markdown for the selection, else for the message under the pointer", () => {
  const root = document.createElement("div");
  root.innerHTML = '<div data-copy-message="3"><div data-copy-body><p>Hello <strong>you</strong></p></div></div>';
  document.body.append(root);
  const text = root.querySelector("p") as HTMLElement;

  onConversationMenu(new MouseEvent("contextmenu", { cancelable: true, clientX: 5, clientY: 5 }), root, () => "src");
  // The event's target is the root itself: no message under it, so no menu.
  expect(contextMenu.open).toBe(null);

  const onMessage = new MouseEvent("contextmenu", { cancelable: true, clientX: 5, clientY: 5 });
  Object.defineProperty(onMessage, "target", { value: text });
  onConversationMenu(onMessage, root, (key) => (key === "3" ? "Hello **you**" : null));
  expect(labels()).toEqual(["Copy message", "Copy message as Markdown"]);
  expect(onMessage.defaultPrevented).toBe(true);
  contextMenu.open = null;

  const selection = window.getSelection() as Selection;
  const range = document.createRange();
  range.selectNodeContents(text);
  selection.removeAllRanges();
  selection.addRange(range);
  const onWords = new MouseEvent("contextmenu", { cancelable: true, clientX: 5, clientY: 5 });
  Object.defineProperty(onWords, "target", { value: text });
  onConversationMenu(onWords, root, () => null);
  expect(labels()).toEqual(["Copy", "Copy as Markdown"]);
  contextMenu.open = null;
  selection.removeAllRanges();
  root.remove();
});

it("Mod+A in a conversation selects the conversation, not the window; in a field it is the field's", () => {
  const root = document.createElement("div");
  root.tabIndex = 0;
  root.innerHTML = "<details><summary>Ran 3 commands</summary><p>out</p></details><p>Done.</p><textarea></textarea>";
  const outside = document.createElement("p");
  outside.textContent = "Tasks";
  document.body.append(outside, root);
  const press = (target: EventTarget, init: KeyboardEventInit) => {
    const event = new KeyboardEvent("keydown", { code: "KeyA", cancelable: true, ...init });
    Object.defineProperty(event, "target", { value: target });
    return { event, done: selectAllIn(root, event, true) };
  };
  const selection = window.getSelection() as Selection;
  selection.removeAllRanges();

  const { event, done } = press(root, { metaKey: true });
  expect(done).toBe(true);
  expect(event.defaultPrevented).toBe(true);
  expect(selection.containsNode(root.querySelector("summary") as Node, true)).toBe(true);
  expect(selection.getRangeAt(0).commonAncestorContainer).toBe(root);

  // Ctrl on a Mac, a field, or the focus outside the conversation: the browser's own.
  expect(press(root, { ctrlKey: true }).done).toBe(false);
  expect(press(root.querySelector("textarea") as Element, { metaKey: true }).done).toBe(false);
  expect(press(outside, { metaKey: true }).done).toBe(false);

  selection.removeAllRanges();
  root.remove();
  outside.remove();
});

it("a drag over a step's line keeps its words selected and the fold as it was; a click opens it", () => {
  const root = document.createElement("div");
  root.innerHTML = "<details><summary>Ran <code>ls -la</code></summary><p>out</p></details><p>Done.</p>";
  document.body.append(root);
  const summary = root.querySelector("summary") as HTMLElement;
  const click = (x: number) => {
    const event = new MouseEvent("click", { cancelable: true, clientX: x, clientY: 10 });
    Object.defineProperty(event, "target", { value: summary.querySelector("code") });
    return keepFoldUnderSelection(root, event, { x: 10, y: 10 });
  };
  const selection = window.getSelection() as Selection;
  selection.selectAllChildren(summary.querySelector("code") as Node);
  // Pressed and let go in place: a click, even inside a selection made before (Mod+A) or on a double click.
  expect(click(12)).toBe(false);
  // Dragged over its words.
  expect(click(60)).toBe(true);
  // A drag that selected words elsewhere leaves the line's click alone.
  selection.selectAllChildren(root.querySelector("p:last-child") as Node);
  expect(click(60)).toBe(false);
  selection.removeAllRanges();
  root.remove();
});
