// Parsing, matching and display of shortcut strings such as `Mod+Shift+P`.
// `Mod` is Cmd on Apple keyboards and Ctrl elsewhere.

export type Shortcut = {
  /** Lower-case `KeyboardEvent.key`, e.g. `p`, `enter`, `f1`. */
  key: string;
  ctrl: boolean;
  meta: boolean;
  alt: boolean;
  shift: boolean;
};

/** Whether `Mod` means Cmd. Decided by the keyboard the browser reports, not by the core. */
export function isApple(): boolean {
  return typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);
}

/** Whether the UI runs in a regular browser tab (headless mode) rather than the desktop window. */
export function inBrowserTab(): boolean {
  return typeof window !== "undefined" && !("__TAURI_INTERNALS__" in window);
}

/**
 * Shortcuts a browser keeps for itself (close tab, switch tabs, print, new
 * window), with the stand-ins used in headless mode. The desktop window gets the originals.
 */
const BROWSER_SAFE: Record<string, string> = {
  "Mod+W": "Alt+W",
  "Ctrl+Tab": "Alt+]",
  "Ctrl+Shift+Tab": "Alt+[",
  "Mod+P": "Alt+P",
  "Mod+Shift+A": "Alt+Shift+A",
  "Mod+Shift+R": "Alt+Shift+R",
  "Ctrl+Shift+G": "Alt+Shift+G",
  "Mod+N": "Alt+N",
  // Ctrl+J opens the browser's downloads.
  "Mod+J": "Alt+J",
  // So Alt+J (next part) moves aside for it.
  "Alt+J": "Alt+Shift+J",
  "Mod+Shift+T": "Alt+Shift+T",
  // Ctrl+H is the browser's history; Replace in file keeps its other key.
  "Mod+H": "Mod+Alt+F",
  // Alt+digit switches browser tabs on Linux too.
  "Mod+1": "Mod+Alt+1",
  "Mod+2": "Mod+Alt+2",
};

/** The shortcut that is live where the UI runs: `keys` itself, or its browser-safe stand-in. */
export function liveKeys(keys: string, browser: boolean): string {
  return (browser && BROWSER_SAFE[keys]) || keys;
}

/** Parses `Mod+Shift+P`; returns null for a malformed string. */
export function parseShortcut(text: string, apple: boolean): Shortcut | null {
  const parts = text.split("+");
  const key = parts.pop()?.toLowerCase();
  if (!key) return null;
  const shortcut: Shortcut = { key, ctrl: false, meta: false, alt: false, shift: false };
  for (const part of parts) {
    switch (part) {
      case "Mod":
        if (apple) shortcut.meta = true;
        else shortcut.ctrl = true;
        break;
      case "Ctrl":
        shortcut.ctrl = true;
        break;
      case "Alt":
        shortcut.alt = true;
        break;
      case "Shift":
        shortcut.shift = true;
        break;
      default:
        return null;
    }
  }
  return shortcut;
}

const PUNCTUATION: Record<string, string> = {
  BracketLeft: "[",
  BracketRight: "]",
  Comma: ",",
  Period: ".",
  Slash: "/",
  Semicolon: ";",
  Quote: "'",
  Backslash: "\\",
  Minus: "-",
  Equal: "=",
  Backquote: "`",
};

type KeyEventLike = Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey">;

/**
 * The pressed key, lower-case. Latin letters come from the layout, so `Mod+Z`
 * follows the key labelled Z. Punctuation always comes from the physical key:
 * layouts put other characters there (an apostrophe on the Ukrainian Backquote
 * key, Shift's `~`, Option's quote marks), and shortcuts name the US key.
 * Other characters fall back to the physical letter or digit, so `Mod+P`
 * works whatever the input language; so does a dead key (Option+N on a Mac
 * starts a tilde), which has no character of its own.
 */
function pressedKey(event: KeyEventLike): string {
  const key = event.key.toLowerCase();
  const typed = key === "dead" ? "" : key;
  if (typed.length > 1) return typed;
  if (typed >= "a" && typed <= "z") return typed;
  const punctuation = PUNCTUATION[event.code];
  if (punctuation) return punctuation;
  if (typed >= " " && typed <= "~") return typed;
  const physical = /^(?:Key([A-Z])|Digit(\d))$/.exec(event.code);
  if (physical) return (physical[1] ?? physical[2] ?? "").toLowerCase();
  return key;
}

export function matchesShortcut(event: KeyEventLike, shortcut: Shortcut): boolean {
  return (
    pressedKey(event) === shortcut.key &&
    event.ctrlKey === shortcut.ctrl &&
    event.metaKey === shortcut.meta &&
    event.altKey === shortcut.alt &&
    event.shiftKey === shortcut.shift
  );
}

/**
 * Label for menus and the palette: `⇧⌘P` on Apple keyboards, `Ctrl+Shift+P`
 * elsewhere. A chord such as `Mod+K Mod+I` is formatted press by press; it is
 * shown only, since the widget that owns it (the editor) handles the keys.
 */
export function formatShortcut(text: string, apple: boolean): string {
  return text
    .split(" ")
    .map((press) => formatPress(press, apple))
    .join(" ");
}

function formatPress(text: string, apple: boolean): string {
  const shortcut = parseShortcut(text, apple);
  if (!shortcut) return text;
  // Arrow keys as people name them: Alt+Left.
  const key =
    shortcut.key.length === 1 ? shortcut.key.toUpperCase() : (text.split("+").pop() ?? "").replace(/^Arrow/, "");
  if (apple) {
    return `${shortcut.ctrl ? "⌃" : ""}${shortcut.alt ? "⌥" : ""}${shortcut.shift ? "⇧" : ""}${shortcut.meta ? "⌘" : ""}${key}`;
  }
  const mods = [shortcut.ctrl && "Ctrl", shortcut.alt && "Alt", shortcut.shift && "Shift"].filter(Boolean);
  return [...mods, key].join("+");
}
