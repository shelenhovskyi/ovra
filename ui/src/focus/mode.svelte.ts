// Which view the window shows (docs/specs/tasks-window.md): Tasks, the
// agents' work without the IDE, or Code, the IDE. `on` is true for Tasks.
// Kept here rather than in the workspace state, like the main view: only
// the shell and the Tasks view care.

const KEY = "ovra.view";
/** Focus mode's key, from before Tasks replaced it; dropped on the first switch. */
const OLD_KEY = "ovra.focus";

export class FocusMode {
  on = $state(read());

  set(on: boolean): void {
    this.on = on;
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

/** A command that shows an IDE panel Tasks hides (Git, Search, Files) switches to Code first, rather than doing nothing. */
export function leaveFocus(): void {
  if (focusMode.on) focusMode.set(false);
}
