// The keys the person presses for the shortcut that brings Ovra up from any
// app, in Ovra's notation (`Alt+Space`, `Mod` for Cmd on a Mac and Ctrl
// elsewhere). Read from the physical key (`KeyboardEvent.code`), so a
// Ukrainian layout records the same keys as an English one. The app checks
// that they hold Alt or two modifiers (`app/src/outside.rs`).

/** Suggested when the person turns the shortcut on. */
export const DEFAULT_SHORTCUT = "Alt+Space";

type KeyEventLike = Pick<KeyboardEvent, "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey">;

/** The plain key: a letter, a digit, Space or F1 to F12; null for any other. */
function plainKey(code: string): string | null {
  const named = /^(?:Key([A-Z])|Digit(\d))$/.exec(code);
  if (named) return named[1] ?? named[2] ?? null;
  if (code === "Space") return "Space";
  const f = /^F(\d{1,2})$/.exec(code);
  return f && Number(f[1]) >= 1 && Number(f[1]) <= 12 ? code : null;
}

/** The keys `event` presses, or null while only modifiers are down or for a key a shortcut cannot use. */
export function pressedKeys(event: KeyEventLike, apple: boolean): string | null {
  const key = plainKey(event.code);
  if (!key) return null;
  // The Windows key belongs to the system.
  if (event.metaKey && !apple) return null;
  const mods = [
    apple && event.ctrlKey && "Ctrl",
    ((apple && event.metaKey) || (!apple && event.ctrlKey)) && "Mod",
    event.altKey && "Alt",
    event.shiftKey && "Shift",
  ].filter((m): m is string => typeof m === "string");
  if (mods.length === 0) return null;
  return [...mods, key].join("+");
}
