// The side's tabs the person chose not to see (a right-click on the tab strip,
// or "Choose side tabs" in the palette), kept in the page's storage across
// reloads. A hidden tab still opens when something asks for it: see `shownTabs`.

import type { SideTab } from "../shell/workspace.svelte";

const KEY = "ovra.side.hidden";

type Store = Pick<Storage, "getItem" | "setItem">;

function store(): Store | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

export class HiddenTabs {
  #ids = $state<SideTab[]>([]);

  constructor(private readonly storage: Store | null) {
    try {
      const raw: unknown = JSON.parse(storage?.getItem(KEY) ?? "null");
      if (Array.isArray(raw)) this.#ids = raw.filter((id): id is SideTab => typeof id === "string");
    } catch {
      // Nothing kept, or unreadable: every tab shows.
    }
  }

  get ids(): readonly SideTab[] {
    return this.#ids;
  }

  has(id: SideTab): boolean {
    return this.#ids.includes(id);
  }

  /** Hides `id` or shows it again. */
  toggle(id: SideTab): void {
    this.#ids = this.has(id) ? this.#ids.filter((each) => each !== id) : [...this.#ids, id];
    try {
      this.storage?.setItem(KEY, JSON.stringify(this.#ids));
    } catch {
      // A full or blocked store only loses the choice at the next reload.
    }
  }
}

export const hiddenTabs = new HiddenTabs(store());
