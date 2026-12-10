// The UI's side of Export all and Import (docs/specs/export-import.md):
// its own preferences, the `localStorage` keys that start with `ovra.`,
// go into the export, and an import sets those not set here.
import type { Project } from "../lib/protocol";

const PREFIX = "ovra.";
/** Not under the prefix, so an export never carries it. */
const RESULT = "ovra-import-result";

/** The preferences to export. */
export function readUi(storage: Storage): Record<string, string> {
  const ui: Record<string, string> = {};
  for (let i = 0; i < storage.length; i++) {
    const key = storage.key(i);
    const value = key === null ? null : storage.getItem(key);
    if (key?.startsWith(PREFIX) && value !== null) ui[key] = value;
  }
  return ui;
}

/** Sets the imported preferences not set here; how many it set. */
export function applyUi(storage: Storage, ui: Record<string, string>): number {
  let set = 0;
  for (const [key, value] of Object.entries(ui)) {
    if (!key.startsWith(PREFIX) || storage.getItem(key) !== null) continue;
    storage.setItem(key, value);
    set++;
  }
  return set;
}

export type ImportResult = { said: string; missing: Project[] };

/** Keeps what an import said across the reload that applies its preferences. */
export function keepResult(result: ImportResult): void {
  sessionStorage.setItem(RESULT, JSON.stringify(result));
}

/** What an import said before the reload, once. */
export function takeResult(): ImportResult | null {
  const json = sessionStorage.getItem(RESULT);
  sessionStorage.removeItem(RESULT);
  if (!json) return null;
  try {
    return JSON.parse(json) as ImportResult;
  } catch {
    return null;
  }
}
