// The size of the conversation panel a list row opens while the centre is
// hidden (ListShell): dragged by its corner or edges and kept for the next
// time in localStorage `ovra.row-panel`.

const KEY = "ovra.row-panel";

export type PanelSize = { w: number; h: number };

/** The size before the person drags it. */
export const PANEL_DEFAULT: PanelSize = { w: 528, h: 720 };
/** The smallest it gets: a reply box and a few lines. */
export const PANEL_MIN: PanelSize = { w: 360, h: 280 };
/** The room kept between the panel and the window's edges. */
export const PANEL_EDGE = 8;
/** The gap between the list and the panel (the tip sits in it). */
export const PANEL_GAP = 10;
/** How far above the row's middle the panel's top lies, room permitting. */
export const PANEL_LEAD = 40;

/** `size` kept between the least size and `room`. */
export function clampPanel(size: PanelSize, room: PanelSize): PanelSize {
  const keep = (value: number, least: number, most: number) => Math.round(Math.max(least, Math.min(most, value)));
  return {
    w: keep(size.w, PANEL_MIN.w, Math.max(PANEL_MIN.w, room.w)),
    h: keep(size.h, PANEL_MIN.h, Math.max(PANEL_MIN.h, room.h)),
  };
}

export function loadPanelSize(): PanelSize {
  try {
    const raw = JSON.parse(localStorage.getItem(KEY) ?? "null") as Partial<PanelSize> | null;
    const ok = (n: unknown): n is number => typeof n === "number" && Number.isFinite(n);
    if (raw && ok(raw.w) && ok(raw.h)) return clampPanel({ w: raw.w, h: raw.h }, { w: 4000, h: 4000 });
  } catch {
    // A damaged value: the default size.
  }
  return { ...PANEL_DEFAULT };
}

export function savePanelSize(size: PanelSize): void {
  try {
    localStorage.setItem(KEY, JSON.stringify(size));
  } catch {
    // Private mode or a full store: the size lasts this window only.
  }
}
