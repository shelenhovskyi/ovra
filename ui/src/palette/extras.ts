// What the board adds to "Search or run": its tasks, ranked with the files
// and commands, and what to do with the typed text itself (start it as a
// task, or send it to the open one), listed after every match. The classic
// window adds nothing.

import type { Entry } from "./sources";

export type SearchExtras = {
  /** Ranked like the files, each group on its own: the project's tasks. */
  entries: () => Entry[];
  /** Rows for the typed text, listed last, under "Ask agent". */
  forText: (text: string) => Entry[];
};

let current: SearchExtras | null = null;

/** Adds `extras` to "Search or run"; returns a function that takes them away again. */
export function provideSearchExtras(extras: SearchExtras): () => void {
  current = extras;
  return () => {
    if (current === extras) current = null;
  };
}

export function searchExtras(): SearchExtras | null {
  return current;
}
