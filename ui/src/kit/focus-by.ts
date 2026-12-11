// Where the focus came from, for the rings that only the Tab key should draw.
//
// A scroll area that is a tab stop (the conversation, a log, a file's lines:
// `data-region`) is as big as the view. The browser's `:focus-visible` also
// matches it when the focus lands there by program after any key (Esc closing
// a menu, a Jump, the window coming back from another app), and the ring then
// framed the whole conversation (owner, 2026-12-11). Such an area shows its
// ring only while the person walks the page with Tab, which is when they need
// to see where they are; theme.css reads `data-focus-tab` on the root.

/** Marks the root while the focus last moved by the Tab key; returns the undo. */
export function trackTabFocus(doc: Document): () => void {
  const root = doc.documentElement;
  let tabbing = false;
  const onKey = (event: KeyboardEvent) => {
    tabbing = event.code === "Tab" && !event.altKey && !event.ctrlKey && !event.metaKey;
  };
  const onPointer = () => {
    tabbing = false;
  };
  const onFocus = () => {
    root.toggleAttribute("data-focus-tab", tabbing);
    // One Tab moves the focus once: a later move by program is not the person's.
    tabbing = false;
  };
  doc.addEventListener("keydown", onKey, true);
  doc.addEventListener("pointerdown", onPointer, true);
  doc.addEventListener("focusin", onFocus, true);
  return () => {
    doc.removeEventListener("keydown", onKey, true);
    doc.removeEventListener("pointerdown", onPointer, true);
    doc.removeEventListener("focusin", onFocus, true);
    root.removeAttribute("data-focus-tab");
  };
}
