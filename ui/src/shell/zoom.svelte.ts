// The window's size (Settings > General > Window size; Mod+= / Mod+- / Mod+0
// in the desktop app): the whole window drawn larger or smaller, for a small
// laptop, a projector or low vision. The app zooms its webview
// (`Transport.setZoom`); a browser tab keeps its own zoom keys, so headless
// mode registers nothing. Kept in the page's storage across restarts.

import { registerCommand } from "../keys/commands";

const KEY = "ovra.window.zoom";

/** The sizes offered, as a share of the default. */
export const ZOOM_STEPS = [0.9, 1, 1.1, 1.25, 1.5, 1.75, 2] as const;

function store(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

function load(): number {
  try {
    const raw = Number(store()?.getItem(KEY));
    return ZOOM_STEPS.includes(raw as (typeof ZOOM_STEPS)[number]) ? raw : 1;
  } catch {
    return 1;
  }
}

class WindowZoom {
  #level = $state(load());

  /** One of `ZOOM_STEPS`; 1 is the default. */
  get level(): number {
    return this.#level;
  }
  set level(value: number) {
    if (!ZOOM_STEPS.includes(value as (typeof ZOOM_STEPS)[number])) return;
    this.#level = value;
    try {
      if (value === 1) store()?.removeItem(KEY);
      else store()?.setItem(KEY, String(value));
    } catch {
      // A full or blocked store only loses the memory.
    }
  }

  /** One step larger (`1`), smaller (`-1`), or back to the default (`0`). */
  step(by: -1 | 0 | 1): void {
    if (by === 0) {
      this.level = 1;
      return;
    }
    const at = ZOOM_STEPS.indexOf(this.#level as (typeof ZOOM_STEPS)[number]);
    const next = ZOOM_STEPS[Math.min(ZOOM_STEPS.length - 1, Math.max(0, at + by))];
    if (next !== undefined) this.level = next;
  }
}

export const windowZoom = new WindowZoom();

/** How a size reads in Settings: `125%`. */
export function zoomLabel(level: number): string {
  return `${Math.round(level * 100)}%`;
}

/**
 * Mod+= / Mod+- / Mod+0 for the window, where the app can zoom it; returns a
 * function that unregisters them. A browser tab registers none: its own zoom
 * keys do the same there.
 */
export function registerZoomCommands(canZoom: boolean): () => void {
  if (!canZoom) return () => {};
  const keywords = ["zoom", "bigger", "smaller", "text size", "font", "window size"];
  const off = [
    registerCommand({
      id: "window.zoom_in",
      title: "Zoom in",
      keys: "Mod+=",
      category: "View",
      keywords,
      run: () => windowZoom.step(1),
    }),
    registerCommand({
      id: "window.zoom_out",
      title: "Zoom out",
      keys: "Mod+-",
      category: "View",
      keywords,
      run: () => windowZoom.step(-1),
    }),
    registerCommand({
      id: "window.zoom_reset",
      title: "Actual size",
      keys: "Mod+0",
      category: "View",
      keywords,
      run: () => windowZoom.step(0),
    }),
  ];
  return () => {
    for (const unregister of off) unregister();
  };
}
