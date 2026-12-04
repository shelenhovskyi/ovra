// What Ovra shows outside its window, kept in the page's storage so it
// survives a reload; Settings > General changes it. The menu-bar icon is on
// until the person turns it off (owner, 2026-12-04: it is kept as `menu_icon`,
// so an `icon: false` stored while off was the default does not count); the
// shortcut is off until the person picks keys; the Dock badge is on, as it
// only counts what the window title counts already.

const KEY = "ovra.outside.prefs";

type Store = Pick<Storage, "getItem" | "setItem">;

export class OutsidePrefs {
  #icon = $state(true);
  #badge = $state(true);
  #shortcut = $state<string | null>(null);
  /** Why the app refused the shortcut; for this run only. */
  shortcutError = $state<string | null>(null);

  constructor(private readonly storage: Store | null) {
    try {
      const stored: unknown = JSON.parse(storage?.getItem(KEY) ?? "null");
      if (typeof stored === "object" && stored !== null) {
        if ("menu_icon" in stored) this.#icon = stored.menu_icon !== false;
        if ("badge" in stored) this.#badge = stored.badge !== false;
        if ("shortcut" in stored && typeof stored.shortcut === "string") this.#shortcut = stored.shortcut;
      }
    } catch {
      // Nothing kept, or unreadable: the defaults.
    }
  }

  /** The menu-bar icon (the system tray on Windows and Linux) with what needs the person. */
  get icon(): boolean {
    return this.#icon;
  }

  set icon(on: boolean) {
    this.#icon = on;
    this.save();
  }

  /** The count of what needs the person on the Dock icon. */
  get badge(): boolean {
    return this.#badge;
  }

  set badge(on: boolean) {
    this.#badge = on;
    this.save();
  }

  /** The keys that bring Ovra up from any app (`Alt+Space`); null while off. */
  get shortcut(): string | null {
    return this.#shortcut;
  }

  set shortcut(keys: string | null) {
    this.#shortcut = keys;
    this.shortcutError = null;
    this.save();
  }

  private save(): void {
    try {
      this.storage?.setItem(
        KEY,
        JSON.stringify({ menu_icon: this.#icon, badge: this.#badge, shortcut: this.#shortcut }),
      );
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

export const outsidePrefs = new OutsidePrefs(pageStorage());
