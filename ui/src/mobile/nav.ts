// Back goes where the person came from. Each history entry the app makes
// carries its depth: 0 for the screen the app opened on, one more for each
// screen opened from there. Back steps back through history while the depth
// is above 0, and follows its link otherwise (a notification that opened a
// task straight away goes back to its list, not out of the app).

type Entries = Pick<History, "state" | "replaceState" | "back">;

function depthOf(entries: Entries): number | null {
  const depth = (entries.state as { depth?: unknown } | null)?.depth;
  return typeof depth === "number" ? depth : null;
}

/** On start and on every hash change: a new entry is one deeper than the last; one returned to keeps its own. */
export function arrive(entries: Entries, last: number | null): number {
  const known = depthOf(entries);
  if (known !== null) return known;
  const depth = last === null ? 0 : last + 1;
  entries.replaceState({ depth }, "");
  return depth;
}

/** Back in history when the app made the entry before; false when the link should be followed. */
export function goBack(entries: Entries): boolean {
  if ((depthOf(entries) ?? 0) < 1) return false;
  entries.back();
  return true;
}

/** Swap this screen for another at the same depth (the next request after one is answered). */
export function replaceWith(hash: string, entries: Entries = history): void {
  entries.replaceState({ depth: depthOf(entries) ?? 0 }, "", hash);
  window.dispatchEvent(new HashChangeEvent("hashchange"));
}
