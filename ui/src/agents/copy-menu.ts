// The copy menu of a conversation (task or Coordinator): a right-click on
// selected words offers Copy and Copy as Markdown for them; on a message
// with nothing selected, the same for the whole message. A message's own
// Copy button opens the same two items. The page marks each message with
// `data-copy-message` (its key for `sourceOf`, the Markdown it was written in).

import { isApple } from "../keys/shortcut";
import { announce } from "../kit/announce.svelte";
import { type MenuAnchor, type MenuEntry, openContextMenu } from "../menu/context-menu.svelte";
import { type Copied, cleanCopies, copyable, formatted, markdownOf, selectedIn, writeClipboard } from "./copy";

/** A message's key and the Markdown source it was written in; null when the page no longer has it. */
export type SourceOf = (key: string) => string | null;

/** Copies `what` and says so; `done` runs once it is on the clipboard. */
async function put(what: Copied, done?: () => void): Promise<void> {
  try {
    await writeClipboard(what);
    announce("Copied");
    done?.();
  } catch (error) {
    console.error("copy failed", error);
  }
}

/** The two copy items for `node`'s cleaned content; `source`: its own Markdown, when the page has it. */
function items(node: Node, source: string | null, what: string, done?: () => void): MenuEntry[] {
  return [
    { label: `Copy${what}`, run: () => put(formatted(node), done) },
    { label: `Copy${what} as Markdown`, run: () => put({ markdown: source ?? markdownOf(node) }, done) },
  ];
}

/** The message `el` is in, with its key; null outside one. */
function messageOf(el: Element | null, root: HTMLElement): { el: HTMLElement; key: string } | null {
  const message = el?.closest<HTMLElement>("[data-copy-message]");
  if (!message || !root.contains(message)) return null;
  return { el: message, key: message.dataset.copyMessage ?? "" };
}

/** What of a message is copied: its body when it marks one, else all of it (`copyable` leaves the controls). */
function bodyOf(message: HTMLElement): Node {
  return copyable(message.querySelector("[data-copy-body]") ?? message);
}

/**
 * The right-click in `root`: the copy items for the selection when it is in
 * `root`, else for the message under the pointer. Elsewhere (a link, a
 * field, a control) the event is left alone.
 */
export function onConversationMenu(event: MouseEvent, root: HTMLElement | null | undefined, sourceOf: SourceOf): void {
  if (!root || event.defaultPrevented) return;
  const target = event.target instanceof Element ? event.target : null;
  if (target?.closest("input, textarea, [contenteditable]:not([contenteditable=false])")) return;
  const picked = selectedIn(root, root.ownerDocument.getSelection());
  if (picked) {
    openContextMenu(event, items(picked, null, ""));
    return;
  }
  if (target?.closest("button, a, [role=button], summary")) return;
  const message = messageOf(target, root);
  if (message) openContextMenu(event, items(bodyOf(message.el), sourceOf(message.key), " message"));
}

/** A message's Copy button: the two items under it; `done` says Copied on the button. */
export function openCopyMenu(at: MenuAnchor, button: HTMLElement, sourceOf: SourceOf, done?: () => void): void {
  const message = button.closest<HTMLElement>("[data-copy-message]");
  if (!message) return;
  openContextMenu(at, items(bodyOf(message), sourceOf(message.dataset.copyMessage ?? ""), "", done));
}

/**
 * Mod+A with the focus in the conversation: all of the conversation, not the whole window (the browser's
 * own Select all takes the list, the title bar and the box too). On a Mac the log's `data-page-keys`
 * brings the key here instead of the Edit menu.
 */
export function selectAllIn(root: HTMLElement, event: KeyboardEvent, apple = isApple()): boolean {
  if (event.defaultPrevented || event.code !== "KeyA" || event.altKey || event.shiftKey) return false;
  if (!(apple ? event.metaKey : event.ctrlKey)) return false;
  const target = event.target instanceof Element ? event.target : null;
  if (!target || !root.contains(target)) return false;
  if (target.closest("input, textarea, select, [contenteditable]:not([contenteditable=false])")) return false;
  const selection = root.ownerDocument.getSelection();
  if (!selection) return false;
  event.preventDefault();
  selection.selectAllChildren(root);
  return true;
}

/** Where a press began, to tell a drag from a click. */
export type PressAt = { x: number; y: number } | null;

/**
 * A drag that ends on a fold's line (a step, a burst): its words stay selected and the fold stays as it
 * was. A click without a drag still opens or closes it, also inside a selection made before (Mod+A),
 * and a double click on a word selects it and leaves the fold as it was.
 */
export function keepFoldUnderSelection(root: HTMLElement, event: MouseEvent, from: PressAt): boolean {
  if (!from || Math.hypot(event.clientX - from.x, event.clientY - from.y) <= 4) return false;
  const summary = event.target instanceof Element ? event.target.closest("summary") : null;
  if (!summary || !root.contains(summary)) return false;
  const selection = root.ownerDocument.getSelection();
  if (!selection || selection.isCollapsed || selection.rangeCount === 0) return false;
  if (!selection.getRangeAt(0).intersectsNode(summary)) return false;
  event.preventDefault();
  return true;
}

/** A conversation's copying, attached to its log: Mod+C copies cleaned, a right-click offers the copy items, Mod+A selects it all. */
export function conversationCopy(root: HTMLElement, sourceOf: SourceOf): () => void {
  const onmenu = (event: MouseEvent) => onConversationMenu(event, root, sourceOf);
  const onkey = (event: KeyboardEvent) => void selectAllIn(root, event);
  let from: PressAt = null;
  const onpress = (event: PointerEvent) => {
    from = { x: event.clientX, y: event.clientY };
  };
  const onclick = (event: MouseEvent) => void keepFoldUnderSelection(root, event, from);
  const stop = cleanCopies(root);
  root.addEventListener("contextmenu", onmenu);
  root.addEventListener("keydown", onkey);
  root.addEventListener("pointerdown", onpress);
  root.addEventListener("click", onclick);
  return () => {
    stop();
    root.removeEventListener("contextmenu", onmenu);
    root.removeEventListener("keydown", onkey);
    root.removeEventListener("pointerdown", onpress);
    root.removeEventListener("click", onclick);
  };
}
