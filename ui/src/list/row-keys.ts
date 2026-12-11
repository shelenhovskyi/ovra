// Mod+1…9 opens the Nth project on the project rail, as browser tabs do
// (owner's rail design, R10; list/rail/marks.ts `railOrder`). In a browser
// tab, which keeps Mod+digit for its own tabs, Mod+Alt+1…9.

/** The keys as Settings > Keyboard and the tooltips say them. */
export function rowKeys(browser: boolean): string {
  return browser ? "Mod+Alt+" : "Mod+";
}

/** The row number a key press asks for, or null when it is no row key. */
export function rowDigit(
  event: Pick<KeyboardEvent, "code" | "ctrlKey" | "metaKey" | "altKey" | "shiftKey">,
  apple: boolean,
  browser: boolean,
): number | null {
  const digit = /^Digit([1-9])$/.exec(event.code)?.[1];
  if (!digit || event.shiftKey || event.altKey !== browser) return null;
  if (apple ? !event.metaKey || event.ctrlKey : !event.ctrlKey || event.metaKey) return null;
  return Number(digit);
}
