// Which view the window shows (docs/specs/tasks-window.md): Tasks, the
// agents' work without the IDE, or Code, the IDE. `on` is true for Tasks.
// Kept here rather than in the workspace state, like the main view: only
// the shell and the Tasks view care.

const KEY = "ovra.view";
/** Focus mode's key, from before Tasks replaced it; dropped on the first switch. */
const OLD_KEY = "ovra.focus";

/** What Tasks shows over the task besides a main view (Reviews, History…): a file, a diff or the agent browser. */
export type Peek = "file" | "diff" | "browser";

export class FocusMode {
  on = $state(read());
  /** A file, diff or the browser shown over Tasks, until the person goes back to the task or to Code. */
  peek = $state<Peek | null>(null);

  set(on: boolean): void {
    this.on = on;
    this.peek = null;
    try {
      localStorage.setItem(KEY, on ? "tasks" : "code");
      localStorage.removeItem(OLD_KEY);
    } catch {
      // Storage may be blocked: the view lasts for this window only.
    }
  }

  toggle(): void {
    this.set(!this.on);
  }
}

function read(): boolean {
  try {
    // Tasks is the home: a first visit starts there, as does anyone who had Focus on.
    const view = localStorage.getItem(KEY);
    return view ? view === "tasks" : true;
  } catch {
    return true;
  }
}

export const focusMode = new FocusMode();

/**
 * A file or diff opened from a task: in Tasks it shows over the task, with a
 * way back to it and one to Code (docs/specs/tasks-window.md); in Code it simply opens.
 */
export function peekFrom(kind: "file" | "diff"): void {
  if (focusMode.on) focusMode.peek = kind;
}

/** A command that shows an IDE panel Tasks hides (Git, Search, Files) switches to Code first, rather than doing nothing. */
export function leaveFocus(): void {
  if (focusMode.on) focusMode.set(false);
}
