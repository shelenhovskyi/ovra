// The keys a person presses to bind a command in Settings > Keyboard, in
// Ovra's notation (`Mod+Shift+K`). The key is read as the matcher reads it
// (`pressedKey`): Latin letters from the layout, punctuation and other
// letters from the physical key, so a binding made on one layout works on
// another.

import { parseShortcut, pressedKey } from "./shortcut";

type KeyEventLike = Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey">;

/** Keys with a name, as `KeyboardEvent.key` spells them. */
const NAMED = [
  "Enter",
  "Tab",
  "Backspace",
  "Delete",
  "Insert",
  "Home",
  "End",
  "PageUp",
  "PageDown",
  "ArrowUp",
  "ArrowDown",
  "ArrowLeft",
  "ArrowRight",
  ...Array.from({ length: 12 }, (_, i) => `F${i + 1}`),
];

/**
 * The keys `event` presses, or null while only modifiers are down and for
 * keys that would take typing away: a binding holds Ctrl, Cmd or Alt, or is
 * a function key.
 */
export function recordedKeys(event: KeyEventLike, apple: boolean): string | null {
  const pressed = pressedKey(event);
  const key = pressed.length === 1 ? pressed.toUpperCase() : NAMED.find((name) => name.toLowerCase() === pressed);
  if (!key || key === " ") return null;
  // The Windows key belongs to the system.
  if (event.metaKey && !apple) return null;
  const mod = apple ? event.metaKey : event.ctrlKey;
  const ctrl = apple && event.ctrlKey;
  if (!mod && !ctrl && !event.altKey && !/^F\d/.test(key)) return null;
  const mods = [ctrl && "Ctrl", mod && "Mod", event.altKey && "Alt", event.shiftKey && "Shift"].filter(
    (m): m is string => typeof m === "string",
  );
  return [...mods, key].join("+");
}

/** Whether two shortcuts are the same keys, however they are written (`Alt+Mod+E`, `Mod+Alt+E`). */
export function sameKeys(a: string, b: string, apple: boolean): boolean {
  const x = parseShortcut(a, apple);
  const y = parseShortcut(b, apple);
  return (
    x !== null &&
    y !== null &&
    x.key === y.key &&
    x.ctrl === y.ctrl &&
    x.meta === y.meta &&
    x.alt === y.alt &&
    x.shift === y.shift
  );
}

/** The editing keys and Quit: they stay the system's and no command takes them. */
const KEPT = ["Mod+A", "Mod+C", "Mod+V", "Mod+X", "Mod+Z", "Mod+Shift+Z", "Mod+Q"];

/** Whether `keys` stay what the system makes them, so no command may be bound to them. */
export function keptKeys(keys: string, apple: boolean): boolean {
  return KEPT.some((kept) => sameKeys(kept, keys, apple));
}

/** Whether a command's keys can be changed: one press, not a chord the editor handles. */
export function rebindable(keys: string, apple: boolean): boolean {
  return !keys.includes(" ") && parseShortcut(keys, apple) !== null && !keptKeys(keys, apple);
}
