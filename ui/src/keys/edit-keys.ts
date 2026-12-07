// The editing keys a focused field leaves to the system (`Transport.setEditKeys`).
// On a Mac the app hands Command keys to the page first, so the file tree and
// the terminal hear ⌘C and ⌘V; a text field's paste, though, works only
// through the Edit menu, so while one has focus its keys skip the page.

/** Input types the person types text into. */
const TEXT_INPUTS = new Set(["text", "search", "url", "email", "tel", "password", "number", ""]);

/** The letters of ⌘A ⌘C ⌘V ⌘X ⌘Z (and ⇧⌘Z) that `el`, focused, leaves to the system. */
export function editKeysFor(el: Element | null): string {
  if (!el) return "";
  // The terminal copies its own selection; the system's paste reaches the shell.
  if (el.closest(".xterm")) return "v";
  // The code editor keeps its own select all and undo; cut, copy and paste are the system's events.
  if (el.closest(".cm-content")) return "cvx";
  if (el instanceof HTMLTextAreaElement) return "acvxz";
  if (el instanceof HTMLInputElement) return TEXT_INPUTS.has(el.type) ? "acvxz" : "";
  if (
    el instanceof HTMLElement &&
    (el.isContentEditable || el.closest('[contenteditable]:not([contenteditable="false"])'))
  )
    return "acvxz";
  return "";
}

/** Tells `send` the keys of whatever has focus in `target`, as focus moves; returns the cleanup. */
export function installEditKeys(target: Window, send: (keys: string) => void): () => void {
  let sent: string | null = null;
  const tell = (keys: string) => {
    if (keys === sent) return;
    sent = keys;
    send(keys);
  };
  const focusin = (event: FocusEvent) => tell(editKeysFor(event.target instanceof Element ? event.target : null));
  // Focus leaving for nothing in the page (its body) gives the keys back to the page;
  // leaving the window keeps them, so the field pastes when the person comes back.
  const focusout = (event: FocusEvent) => {
    if (!(event.relatedTarget instanceof Element) && target.document.hasFocus()) tell("");
  };
  target.addEventListener("focusin", focusin);
  target.addEventListener("focusout", focusout);
  tell(editKeysFor(target.document.activeElement));
  return () => {
    target.removeEventListener("focusin", focusin);
    target.removeEventListener("focusout", focusout);
  };
}
