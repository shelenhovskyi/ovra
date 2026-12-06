// "Sees what I have open" (docs/specs/sees.md): a switch on the message
// box that lets the agent see the side panel's tab, the file it shows, the
// lines on screen, the cursor and what is selected. Each message carries
// it as one `view` item, only when it changed since the last one to that
// task; the core names the file and puts the selected text inside
// `untrusted`. A file or a selection the core marks as maybe secret is
// left out rather than asked about: nobody chose to send it.

import type { ContextItem, ContextWhat, ProjectId } from "../lib/protocol";
import type { Transport } from "../lib/transport";

export type View = Extract<ContextWhat, { kind: "view" }>;

/** The selected text that goes, at most, in UTF-8 bytes: enough to point at, few tokens. */
export const MAX_SELECTED = 4 * 1024;

const KEY = "ovra.sees";

function stored(): boolean {
  try {
    return typeof localStorage !== "undefined" && localStorage.getItem(KEY) === "1";
  } catch {
    return false;
  }
}

class Sees {
  /** The switch, the same in every box and kept across restarts. */
  on = $state(stored());
  /** Bumped when what is open may have changed in ways no state says (selection, scroll). */
  tick = $state(0);

  set(on: boolean): void {
    this.on = on;
    try {
      localStorage.setItem(KEY, on ? "1" : "0");
    } catch {
      // The choice lasts until the window closes.
    }
  }
}

export const sees = new Sees();

/** What reads the window: registered by the shell, which knows the side and the editor. */
type Source = (session: string | null) => View | null;
let source: Source | null = null;

export function registerViewSource(read: Source): () => void {
  source = read;
  return () => {
    if (source === read) source = null;
  };
}

/** What the person has open now, as the agent of `session` (or a new task) would get it. */
export function currentView(session: string | null): View | null {
  return source?.(session) ?? null;
}

/** The start of `text` that fits in `bytes` of UTF-8. */
export function cut(text: string, bytes = MAX_SELECTED): string {
  const encoder = new TextEncoder();
  if (encoder.encode(text).length <= bytes) return text;
  let low = 0;
  let high = text.length;
  while (low < high) {
    const mid = Math.ceil((low + high) / 2);
    if (encoder.encode(text.slice(0, mid)).length <= bytes) low = mid;
    else high = mid - 1;
  }
  return `${text.slice(0, low)}…`;
}

/** The chip's words: the file (or the tab), its lines on screen and how much is selected. */
export function describeView(view: View | null): { label: string; title: string } {
  if (!view || (!view.tab && !view.path))
    return { label: "Nothing open", title: "The agent sees what you have open: nothing now" };
  const name = view.path ? view.path.slice(view.path.lastIndexOf("/") + 1) : tabName(view.tab ?? "");
  const lines = view.lines ? `lines ${view.lines[0]}–${view.lines[1]}` : null;
  const selected = view.selected_lines
    ? `selected ${span(view.selected_lines)}`
    : view.selected
      ? "selected text"
      : null;
  const label = [name, selected ?? lines].filter(Boolean).join(" · ");
  const title = [
    view.tab ? `${tabName(view.tab)} tab` : null,
    view.path ?? null,
    lines,
    view.cursor ? `cursor on line ${view.cursor}` : null,
    selected,
  ]
    .filter(Boolean)
    .join(", ");
  return { label, title: `The agent sees: ${title}` };
}

function span([from, to]: [number, number]): string {
  return from === to ? `line ${from}` : `lines ${from}–${to}`;
}

function tabName(tab: string): string {
  return tab.charAt(0).toUpperCase() + tab.slice(1);
}

/**
 * What a message to `target` says of `view`, given what the last one to it
 * said: nothing when nothing changed; the selected text only when it is new
 * (the lines alone say the selection is as before).
 */
export function changed(view: View, last: View | undefined): View | null {
  if (last && JSON.stringify(view) === JSON.stringify(last)) return null;
  if (last && view.selected !== undefined && view.selected === last.selected) {
    const { selected: _, ...rest } = view;
    return rest;
  }
  return view;
}

/** What went to each task last; a new task's box always sends it whole. */
const last = new Map<string, View>();

/**
 * The `view` item a message to `target` carries, checked by the core: a
 * file or selection that may hold a secret is dropped, a path the core
 * refuses leaves the tab only. Empty when the switch is off or nothing
 * changed. `target` is a session id, or a box's name such as `new:<project>`.
 */
export async function viewItems(
  transport: Transport,
  project: ProjectId,
  target: string,
  session: string | null,
): Promise<{ items: ContextItem[]; sent: () => void }> {
  const none = { items: [], sent: () => {} };
  if (!sees.on) return none;
  const view = currentView(session);
  if (!view) return none;
  const reply = !target.includes(":");
  const diff = changed(view, reply ? last.get(target) : undefined);
  if (!diff) return none;
  const safe = await checked(transport, project, session, diff);
  if (!safe) return none;
  return {
    items: [safe],
    sent: () => {
      if (reply) last.set(target, view);
    },
  };
}

async function checked(
  transport: Transport,
  project: ProjectId,
  session: string | null,
  view: View,
): Promise<View | null> {
  const { selected: _, selected_lines: __, ...unselected } = view;
  const tabOnly: View = view.tab ? { kind: "view", tab: view.tab } : { kind: "view" };
  try {
    const { data } = await transport.call({
      method: "context.check",
      params: { project, items: [unselected, view], ...(session ? { session } : {}) },
    });
    if (data.notes[0]) return view.tab ? tabOnly : null;
    if (data.notes[1]) return unselected;
    return view;
  } catch {
    // A path outside the project, or the core is gone: the tab alone, or nothing.
    return view.tab ? tabOnly : null;
  }
}
