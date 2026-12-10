// One small app-wide list of the Undo lines on screen, so Cmd+Z (Ctrl+Z)
// outside a text field takes back the newest step without reaching for its
// line. A line offers its undo while it shows and withdraws it when it goes,
// so an entry is valid exactly as long as the line's own Undo.

export type Undo = {
  /** Does what the line's Undo button does, feedback included. */
  run: () => void;
  /** The undo or its step is still running: Cmd+Z waits, as the button does. */
  busy?: () => boolean;
  /** Where the line shows: behind an open dialog it does not count. */
  where?: () => Element | null | undefined;
};

/** How many offers are kept; older ones drop off. */
const KEEP = 5;
const offered: Undo[] = [];

/** Offers `undo` to Cmd+Z; returns the function that withdraws it. */
export function offerUndo(undo: Undo): () => void {
  offered.push(undo);
  if (offered.length > KEEP) offered.shift();
  return () => {
    const at = offered.indexOf(undo);
    if (at >= 0) offered.splice(at, 1);
  };
}

/**
 * Runs the newest undo that counts in `doc` (inside the open dialog, if one
 * is); returns whether there was one, busy or not, so the key is taken.
 */
export function undoLast(doc: Document): boolean {
  const modal = doc.querySelector("[aria-modal='true']");
  for (let i = offered.length - 1; i >= 0; i--) {
    const undo = offered[i];
    if (!undo) continue;
    const el = undo.where?.();
    if (modal && !(el && modal.contains(el))) continue;
    if (!undo.busy?.()) {
      offered.splice(i, 1);
      undo.run();
    }
    return true;
  }
  return false;
}
