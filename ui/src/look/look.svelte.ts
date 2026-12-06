// How Ovra looks (Settings > General > Look): light or dark, following the
// system or chosen, and the theme laid over Paper. Kept in the page's
// storage, as the window size is. `startLook` keeps the document in step:
// `data-scheme` on <html> picks theme.css's light or dark tokens, and a
// <style> element carries the theme's own (look/themes.ts).

import { cleanTheme } from "./file";
import { BUILT_IN, builtIn, type Scheme, type Theme, themeCss } from "./themes";

export type Appearance = "system" | "light" | "dark";

const KEY = "ovra.look";
const STYLE_ID = "ovra-theme";

type Saved = { appearance: Appearance; theme: string; themes: Theme[] };

function store(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

function load(): Saved {
  const fallback: Saved = { appearance: "system", theme: "paper", themes: [] };
  try {
    const raw = JSON.parse(store()?.getItem(KEY) ?? "null") as Partial<Saved> | null;
    if (!raw || typeof raw !== "object") return fallback;
    const appearance = ["system", "light", "dark"].includes(raw.appearance as string)
      ? (raw.appearance as Appearance)
      : "system";
    const themes = Array.isArray(raw.themes)
      ? raw.themes.flatMap((t) => {
          const theme = cleanTheme(t);
          return theme?.id.startsWith("own-") ? [theme] : [];
        })
      : [];
    const theme = typeof raw.theme === "string" ? raw.theme : "paper";
    return { appearance, themes, theme };
  } catch {
    return fallback;
  }
}

function systemScheme(): Scheme {
  return typeof matchMedia === "function" && matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
}

class Look {
  #saved = load();
  appearance = $state<Appearance>(this.#saved.appearance);
  /** The chosen theme's id. */
  themeId = $state(this.#saved.theme);
  /** The person's own themes. */
  themes = $state<Theme[]>(this.#saved.themes);
  /** A theme shown in place of the chosen one while it is looked at (an agent's draft). */
  preview = $state<Theme | null>(null);
  /** A scheme shown in place of the chosen one while its colours are edited. */
  showScheme = $state<Scheme | null>(null);
  /** The system's own scheme, kept by `startLook`. */
  system = $state<Scheme>(systemScheme());

  /** Light or dark, as the window draws it now. */
  get scheme(): Scheme {
    return this.showScheme ?? (this.appearance === "system" ? this.system : this.appearance);
  }

  /** Every theme to choose from: the built-in ones, then the person's. */
  get all(): Theme[] {
    return [...BUILT_IN, ...this.themes];
  }

  /** The theme drawn now. */
  get theme(): Theme {
    return this.preview ?? this.chosen;
  }

  get chosen(): Theme {
    return this.all.find((t) => t.id === this.themeId) ?? (BUILT_IN[0] as Theme);
  }

  setAppearance(appearance: Appearance): void {
    this.appearance = appearance;
    this.#save();
  }

  choose(id: string): void {
    this.preview = null;
    this.themeId = this.all.some((t) => t.id === id) ? id : "paper";
    this.#save();
  }

  /** Adds or replaces one of the person's themes; a built-in id gets a new one. */
  keep(theme: Theme): Theme {
    const own = builtIn(theme.id) ? { ...theme, id: newId() } : theme;
    const at = this.themes.findIndex((t) => t.id === own.id);
    this.themes = at < 0 ? [...this.themes, own] : this.themes.map((t, i) => (i === at ? own : t));
    this.#save();
    return own;
  }

  remove(id: string): void {
    this.themes = this.themes.filter((t) => t.id !== id);
    if (this.themeId === id) this.themeId = "paper";
    this.#save();
  }

  /** Takes what another window saved. */
  reload(): void {
    const saved = load();
    this.appearance = saved.appearance;
    this.themes = saved.themes;
    this.themeId = saved.theme;
  }

  #save(): void {
    try {
      const saved: Saved = { appearance: this.appearance, theme: this.themeId, themes: this.themes };
      if (saved.appearance === "system" && saved.theme === "paper" && !saved.themes.length) store()?.removeItem(KEY);
      else store()?.setItem(KEY, JSON.stringify(saved));
    } catch {
      // A full or blocked store only loses the memory.
    }
  }
}

export function newId(): string {
  return `own-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 7)}`;
}

export const look = new Look();

type Listener = () => void;
const before = new Set<Listener>();
const after = new Set<Listener>();

/** Calls `f` just before the window's colours change (to start a fade). */
export function beforeLookChange(f: Listener): () => void {
  before.add(f);
  return () => before.delete(f);
}

/** Calls `f` once the window's colours changed (for what copies them, like the terminal). */
export function onLookChange(f: Listener): () => void {
  after.add(f);
  return () => after.delete(f);
}

/** Draws `look` on `root` now and on every change; returns a stop. */
export function startLook(root: HTMLElement = document.documentElement): () => void {
  const query = typeof matchMedia === "function" ? matchMedia("(prefers-color-scheme: light)") : null;
  const follow = () => (look.system = query?.matches ? "light" : "dark");
  query?.addEventListener("change", follow);
  // Another window of Ovra changed the look: this one follows.
  const other = (e: StorageEvent) => e.key === KEY && look.reload();
  globalThis.addEventListener?.("storage", other);
  let drawn: string | null = null;
  const draw = () => {
    const scheme = look.scheme;
    const css = themeCss(look.theme, { remote: root.dataset.remote !== undefined });
    const key = `${scheme}\n${css}`;
    if (key === drawn) return;
    const first = drawn === null;
    drawn = key;
    if (!first) for (const f of before) f();
    root.dataset.scheme = scheme;
    let style = root.ownerDocument.getElementById(STYLE_ID);
    if (css) {
      root.dataset.theme = look.theme.id;
      if (!style) {
        style = root.ownerDocument.createElement("style");
        style.id = STYLE_ID;
        root.ownerDocument.head.append(style);
      }
      style.textContent = css;
    } else {
      delete root.dataset.theme;
      style?.remove();
    }
    if (!first) for (const f of after) f();
  };
  // At once, so the first frame already has the person's look.
  draw();
  const stop = $effect.root(() => {
    $effect(draw);
  });
  return () => {
    query?.removeEventListener("change", follow);
    globalThis.removeEventListener?.("storage", other);
    stop();
  };
}
