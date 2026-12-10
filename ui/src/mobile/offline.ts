// When the computer is off: the app opens from its kept files (public/sw.js)
// and says when it last reached the computer, instead of a black screen.

const KEY = "ovra.phone.reached";

export function saveReached(at: number, store: Pick<Storage, "setItem"> = localStorage): void {
  try {
    store.setItem(KEY, String(at));
  } catch {
    // Private mode or full: the line is left out.
  }
}

export function loadReached(store: Pick<Storage, "getItem"> = localStorage): number | null {
  try {
    const at = Number(store.getItem(KEY));
    return Number.isFinite(at) && at > 0 ? at : null;
  } catch {
    return null;
  }
}

/** "Last reached 5 min ago", or null when never. */
export function reachedWords(at: number | null, now: number): string | null {
  if (at === null) return null;
  const minutes = Math.max(0, Math.round((now - at) / 60_000));
  if (minutes < 1) return "Last reached just now";
  if (minutes < 60) return `Last reached ${minutes} min ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 48) return `Last reached ${hours} h ago`;
  return `Last reached ${Math.round(hours / 24)} days ago`;
}
