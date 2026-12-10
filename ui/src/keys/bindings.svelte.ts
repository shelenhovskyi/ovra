// The keys the person chose for commands in Settings > Keyboard, in place of
// their defaults (`Command.keys`), kept in the page's storage so they survive
// a restart. `listCommands` hands out the chosen keys, so the key handling,
// menus and tooltips all read the current binding.

const KEY = "ovra.keys.prefs";

type Store = Pick<Storage, "getItem" | "setItem">;

export class KeyBindings {
  #chosen = $state<Record<string, string>>({});

  constructor(private readonly storage: Store | null) {
    try {
      const stored: unknown = JSON.parse(storage?.getItem(KEY) ?? "null");
      if (typeof stored === "object" && stored !== null && !Array.isArray(stored)) {
        for (const [id, keys] of Object.entries(stored)) if (typeof keys === "string") this.#chosen[id] = keys;
      }
    } catch {
      // Nothing kept, or unreadable: the defaults.
    }
  }

  /** The keys chosen for command `id`, or undefined while it keeps its default. */
  get(id: string): string | undefined {
    return this.#chosen[id];
  }

  /** Whether any command has keys of the person's own. */
  get changed(): boolean {
    return Object.keys(this.#chosen).length > 0;
  }

  /** Binds `id` to `keys`; keys equal to its default `fallback` reset it. */
  set(id: string, keys: string, fallback: string | undefined): void {
    if (keys === fallback) delete this.#chosen[id];
    else this.#chosen[id] = keys;
    this.save();
  }

  reset(id: string): void {
    delete this.#chosen[id];
    this.save();
  }

  resetAll(): void {
    this.#chosen = {};
    this.save();
  }

  private save(): void {
    try {
      this.storage?.setItem(KEY, JSON.stringify(this.#chosen));
    } catch {
      // Storage full or off: the choice lasts until the window closes.
    }
  }
}

function pageStorage(): Store | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

export const keyBindings = new KeyBindings(pageStorage());
