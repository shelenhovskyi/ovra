// What each sheet keeps while it is closed (docs/specs/redesign-board.md,
// 2.3): a task's tab, whether it hid the board, the open file, and scroll
// positions. Opening and closing a popover, the composer, Settings or the
// sheet itself never resets these (ROUND-3 rule 3). Tabs, "Hide board", the
// open file and the open sheet of each project survive a reload; scroll
// positions last as long as the window.

import type { ProjectId, SessionId } from "../lib/protocol";
import type { SheetTarget, TaskTab, Workspace } from "../shell/workspace.svelte";

/** What one sheet keeps. */
export type Kept = { tab: TaskTab | null; wide: boolean; file: string | null };

const KEY = "ovra.sheets";
/** Sheets kept across reloads; the least recently used go first. */
const LIMIT = 50;

type Stored = { kept: Record<string, Kept>; open: Record<ProjectId, SheetTarget> };

/** The key a sheet keeps its things under: a task's own, else its kind's (and view's). */
export function sheetKey(target: SheetTarget): string {
  if (target.kind === "task") return `task:${target.session}`;
  if (target.kind === "view") return `view:${target.name}`;
  return target.kind;
}

function storage(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

function load(store: Storage | null): Stored {
  try {
    const raw = JSON.parse(store?.getItem(KEY) ?? "null");
    if (raw && typeof raw === "object" && raw.kept && raw.open) return raw as Stored;
  } catch {
    // Unreadable: start empty.
  }
  return { kept: {}, open: {} };
}

export class SheetMemory {
  #store: Storage | null;
  #kept: Record<string, Kept>;
  #open: Record<ProjectId, SheetTarget>;
  /** Scroll positions by sheet key and scroller name; not saved, and read by no template. */
  #scroll = new Map<string, number>();

  constructor(store: Storage | null = storage()) {
    this.#store = store;
    const stored = load(store);
    this.#kept = $state(stored.kept);
    this.#open = stored.open;
  }

  /** What sheet `key` keeps; a sheet never opened keeps nothing yet. */
  of(key: string): Kept {
    return this.#kept[key] ?? { tab: null, wide: false, file: null };
  }

  /** Changes what sheet `key` keeps. */
  set(key: string, change: Partial<Kept>): void {
    const kept = { ...this.of(key), ...change };
    // Re-inserted, so the order of keys is the order of use.
    delete this.#kept[key];
    this.#kept[key] = kept;
    const keys = Object.keys(this.#kept);
    for (const old of keys.slice(0, Math.max(0, keys.length - LIMIT))) delete this.#kept[old];
    this.#save();
  }

  /** The sheet project `project` showed last, or null. */
  openIn(project: ProjectId): SheetTarget | null {
    return this.#open[project] ?? null;
  }

  /** Notes that project `project` shows `target`, or no sheet. */
  setOpen(project: ProjectId, target: SheetTarget | null): void {
    if (target) this.#open[project] = target;
    else delete this.#open[project];
    this.#save();
  }

  scroll(key: string, name: string): number | undefined {
    return this.#scroll.get(`${key}\n${name}`);
  }

  setScroll(key: string, name: string, top: number): void {
    this.#scroll.set(`${key}\n${name}`, top);
  }

  #save(): void {
    try {
      this.#store?.setItem(KEY, JSON.stringify({ kept: $state.snapshot(this.#kept), open: this.#open }));
    } catch {
      // A full or blocked storage only costs the memory after a reload.
    }
  }
}

/** The window's sheet memory. */
export const sheetMemory = new SheetMemory();

/** Opens task `session` on the tab it had last, or on its conversation. */
export function openTask(workspace: Workspace, session: SessionId, memory = sheetMemory): void {
  const tab = memory.of(sheetKey({ kind: "task", session, tab: "conversation" })).tab ?? "conversation";
  workspace.openSheet({ kind: "task", session, tab });
}

/** Things that show the person scrolled the scroller, after which nothing restores it any more. */
const BY_HAND = ["wheel", "touchstart", "pointerdown", "keydown"] as const;

/**
 * Keeps the scroll position of a scroller inside a sheet under `name`, for
 * the sheet it is in (`data-sheet-key` on an ancestor): restored when it
 * mounts, also while its content is still arriving, until the person
 * scrolls by hand.
 */
export function keepScroll(node: HTMLElement, name: string, memory = sheetMemory) {
  const key = node.closest<HTMLElement>("[data-sheet-key]")?.dataset.sheetKey;
  if (key === undefined) return {};
  let current = name;
  let watcher: MutationObserver | null = null;
  const stopRestoring = () => {
    watcher?.disconnect();
    watcher = null;
  };
  const restore = () => {
    stopRestoring();
    const top = memory.scroll(key, current);
    if (!top) return;
    node.scrollTop = top;
    if (node.scrollTop === top || typeof MutationObserver === "undefined") return;
    // Not there yet: the content is still arriving.
    watcher = new MutationObserver(() => {
      node.scrollTop = top;
      if (node.scrollTop === top) stopRestoring();
    });
    watcher.observe(node, { childList: true, subtree: true, characterData: true });
  };
  const save = () => {
    if (!watcher) memory.setScroll(key, current, node.scrollTop);
  };
  node.addEventListener("scroll", save, { passive: true });
  for (const type of BY_HAND) node.addEventListener(type, stopRestoring, { passive: true });
  restore();
  return {
    update(next: string) {
      if (next === current) return;
      save();
      current = next;
      restore();
    },
    destroy() {
      save();
      stopRestoring();
      node.removeEventListener("scroll", save);
      for (const type of BY_HAND) node.removeEventListener(type, stopRestoring);
    },
  };
}
