// Focus that a view change left on `<body>` (its control went with the old
// view) goes somewhere the person can go on from: the new view's heading or
// first control, or the control that opened it once it closes (KEY-4,
// docs/ux-reviews/2026-12-07-round-12). Focus the person put elsewhere stays.

/** Whether focus is nowhere the person can go on from. */
export function focusLost(): boolean {
  const at = document.activeElement;
  return !at || at === document.body || !at.isConnected;
}

/**
 * An attachment: once the view settles (after a menu has handed focus back),
 * focuses `el` if focus was lost meanwhile.
 */
export function takeLostFocus(el: HTMLElement): () => void {
  const timer = setTimeout(() => {
    if (el.isConnected && focusLost()) el.focus({ preventScroll: true });
  }, 0);
  return () => clearTimeout(timer);
}
