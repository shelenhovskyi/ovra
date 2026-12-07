// Which of the window's three parts show: the task list, the conversation in
// the centre and the side (owner, 2026-12-06, variant A: three buttons in the
// top bar, Mod+B / Mod+Shift+C / Mod+Alt+B). The side's own state stays in
// `workspace.side`; this keeps what the person hid besides it, for the window,
// in localStorage `ovra.layout`.
//
// The conversation and the side are never both hidden: hiding the
// conversation opens the side, closing the side brings the conversation back.
// With the list hidden too, the side lies over the whole window (its `full`
// width), as its expand button has it.

import { focusLost } from "../kit/focus-lost";
import type { Workspace } from "./workspace.svelte";

const KEY = "ovra.layout";

type Saved = { list: boolean; centre: boolean };

function load(): Saved {
  try {
    const raw = JSON.parse(localStorage.getItem(KEY) ?? "null") as Partial<Saved> | null;
    return { list: raw?.list !== false, centre: raw?.centre !== false };
  } catch {
    return { list: true, centre: true };
  }
}

class Layout {
  /** The list, unless the person hid it. */
  list = $state(true);
  /** The conversation, unless the person hid it while the side is open. */
  centre = $state(true);

  constructor() {
    const saved = load();
    this.list = saved.list;
    this.centre = saved.centre;
  }

  save(): void {
    try {
      if (this.list && this.centre) localStorage.removeItem(KEY);
      else localStorage.setItem(KEY, JSON.stringify({ list: this.list, centre: this.centre }));
    } catch {
      // Private mode or a full store: the layout lasts this window only.
    }
  }

  /** Back to every part shown (tests). */
  reset(): void {
    this.list = true;
    this.centre = true;
    this.save();
  }
}

export const layout = new Layout();

/** What shows now, from the side's state and what the person hid. */
export function shown(workspace: Workspace): { list: boolean; centre: boolean; side: boolean } {
  const side = workspace.side;
  const full = side.open && side.width === "full";
  return { list: layout.list && !full, centre: !full && (layout.centre || !side.open), side: side.open };
}

export type Part = "list" | "centre" | "side";

/** Whether `part` is the one part left, which stays. The conversation never is: hiding it opens the side. */
export function lastShown(workspace: Workspace, part: Part): boolean {
  if (part === "centre") return false;
  const now = shown(workspace);
  return now[part] && [now.list, now.centre, now.side].filter(Boolean).length === 1;
}

/** Shows or hides one part. */
export function togglePart(workspace: Workspace, part: Part): void {
  if (lastShown(workspace, part)) return;
  const now = shown(workspace);
  const full = workspace.side.open && workspace.side.width === "full";
  if (part === "list") {
    if (full) {
      // The side steps back beside the list, the conversation stays hidden.
      layout.list = true;
      layout.centre = false;
      workspace.setSide({ width: "side" });
    } else if (now.list) {
      layout.list = false;
      if (!now.centre) workspace.setSide({ width: "full" });
    } else layout.list = true;
  } else if (part === "centre") {
    if (now.centre) {
      layout.centre = false;
      workspace.setSide({ open: true, ...(layout.list ? {} : { width: "full" }) });
    } else {
      layout.centre = true;
      if (full) workspace.setSide({ width: "side" });
    }
  } else if (now.side) {
    layout.centre = true;
    workspace.setSide({ open: false, width: "side" });
  } else workspace.setSide({ open: true, width: "side" });
  layout.save();
  // Focus in the part that went lands in what is left, not on the page (KEY-4).
  setTimeout(() => {
    if (!focusLost()) return;
    const places = [
      "[data-testid=side] [role=tab][aria-selected=true]",
      "[data-testid=side] [role=tab]",
      '[aria-current="page"]',
    ];
    for (const place of places) {
      const to = document.querySelector<HTMLElement>(place);
      if (to) return to.focus();
    }
  }, 0);
}
