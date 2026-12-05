// Which way a file shows when an extension offers a screen for it
// (docs/specs/extensions.md, level 4): the screen or Text, kept per file
// type. A screen that was opening when Ovra stopped makes its type open as
// Text next time.

import type { ExtViewer } from "../lib/protocol/ext";

const CHOICE = "ovra.screen-choice";
const OPENING = "ovra.screen-opening";
/** The choice that shows the file as text. */
export const TEXT = "text";

function store(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

function read(): Record<string, string> {
  try {
    const parsed: unknown = JSON.parse(store()?.getItem(CHOICE) ?? "{}");
    return parsed && typeof parsed === "object" ? (parsed as Record<string, string>) : {};
  } catch {
    return {};
  }
}

function write(choices: Record<string, string>): void {
  try {
    store()?.setItem(CHOICE, JSON.stringify(choices));
  } catch {
    // A full or blocked store only loses the memory.
  }
}

/** `.csv` for `data/a.CSV`; the whole name for one without an extension. */
export function fileType(path: string): string {
  const name = path.slice(path.lastIndexOf("/") + 1).toLowerCase();
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot) : name;
}

/** Remembers that the file at `path` shows as `choice` (an extension's id, or `TEXT`). */
export function choose(path: string, choice: string): void {
  write({ ...read(), [fileType(path)]: choice });
}

/** The screen the file at `path` shows in, of those offered; null for Text. The first one unless the person chose. */
export function chosen(path: string, viewers: ExtViewer[]): ExtViewer | null {
  const choice = read()[fileType(path)];
  if (choice === TEXT) return null;
  return viewers.find((v) => v.ext === choice) ?? viewers[0] ?? null;
}

/** Marks a screen for `path` as opening, until `opened`. */
export function opening(path: string): void {
  try {
    store()?.setItem(OPENING, path);
  } catch {
    // Without a store a restart cannot be told apart; the screen still opens.
  }
}

export function opened(): void {
  store()?.removeItem(OPENING);
}

// Once, as Ovra starts: a screen that was still opening when it stopped.
try {
  const recovered = store()?.getItem(OPENING);
  if (recovered) {
    opened();
    choose(recovered, TEXT);
  }
} catch {
  // Nothing to recover from a blocked store.
}
