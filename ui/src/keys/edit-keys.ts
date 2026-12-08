// The editing keys the page leaves to the system (`Transport.setEditKeys`).
// On a Mac the app hands Command keys to the page first, so the file tree and
// the terminal hear ⌘C and ⌘V. Copying selected text, and a text field's
// paste, work only through the Edit menu, though: every editing key goes
// there unless the focused place handles it on the page. Such a place says
// which letters it handles with `data-page-keys` (the file tree all of them,
// a Changes row ⌘C, a file view, the simulator and a conversation's log ⌘A).

const ALL = "acvxz";

/** Input types the person types text into. */
const TEXT_INPUTS = new Set(["text", "search", "url", "email", "tel", "password", "number", ""]);

function isTextField(el: Element): boolean {
  if (el instanceof HTMLTextAreaElement) return true;
  if (el instanceof HTMLInputElement) return TEXT_INPUTS.has(el.type);
  return (
    el instanceof HTMLElement &&
    (el.isContentEditable || el.closest('[contenteditable]:not([contenteditable="false"])') !== null)
  );
}

/** The letters of ⌘A ⌘C ⌘V ⌘X ⌘Z (and ⇧⌘Z) that the system handles while `el` has focus. */
export function editKeysFor(el: Element | null): string {
  if (!el) return ALL;
  // The terminal copies its own selection; the system's paste reaches the shell.
  if (el.closest(".xterm")) return "avxz";
  // The code editor keeps its own select all and undo; cut, copy and paste are the system's events.
  if (el.closest(".cm-content")) return "cvx";
  if (isTextField(el)) return ALL;
  const own = el.closest<HTMLElement>("[data-page-keys]")?.dataset.pageKeys ?? "";
  return [...ALL].filter((letter) => !own.includes(letter)).join("");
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
  // Focus leaving for nothing in the page (its body) is the page's text: the system copies it.
  // Leaving the window keeps the keys, so the field pastes when the person comes back.
  const focusout = (event: FocusEvent) => {
    if (!(event.relatedTarget instanceof Element) && target.document.hasFocus()) tell(editKeysFor(null));
  };
  target.addEventListener("focusin", focusin);
  target.addEventListener("focusout", focusout);
  tell(editKeysFor(target.document.activeElement));
  return () => {
    target.removeEventListener("focusin", focusin);
    target.removeEventListener("focusout", focusout);
  };
}
