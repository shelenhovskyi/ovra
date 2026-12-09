// Mod+1…9 opens the Nth row of the project block that holds the open page,
// as browser tabs do: 1 is its Coordinator row, then its tasks in list
// order; rows under a fold (done tasks, Later, a task's agents) do not
// count: only rows ProjectBlock numbered (`data-keyed`). In a browser tab, which keeps
// Mod+digit for its own tabs, Mod+Alt+1…9.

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

/** The rows the keys open in `list`, in order: the block's Coordinator row, then the task rows it numbered. */
export function numberedRows(list: ParentNode, project: string, several: boolean): HTMLElement[] {
  const block = list.querySelector(`[data-project="${CSS.escape(project)}"]`);
  const head = several
    ? block?.querySelector<HTMLElement>(`[data-row="coordinator:${CSS.escape(project)}"]`)
    : list.querySelector<HTMLElement>('[data-row="coordinator"]');
  const tasks = block ? [...block.querySelectorAll<HTMLElement>("[data-row][data-keyed]")] : [];
  return [...(head ? [head] : []), ...tasks];
}
