import { expect, it } from "vitest";
import { contextMenu } from "../menu/context-menu.svelte";
import { onConversationMenu } from "./copy-menu";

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
