// Project files dragged out of the window as real files (`Transport.filesOut`).
// A row arms the drag when the button goes down on it (`arm`); the app starts
// it from the real mouse event once the pointer moves, and says so. Once the
// native drag runs the page sees no drag events of its own: a drop back onto
// the window comes through `onDrop` like a file from Finder. While one of our
// drags is out, or just after it ended (the app reports the end before the
// drop), a drop is that drag's, so the areas that took the page's own drag
// (the tree's move, the task box's @ context) still take it.

import type { ProjectId } from "./protocol";
import type { Transport } from "./transport";

/** How long after its end a drop still belongs to our drag, in ms. */
const LATE_DROP_MS = 1000;
/** How far the pointer moves with the button down before it is a drag, in px. */
const SLOP = 4;

/** How long after a drag's end its button-up's click may still come, in ms. */
const SWALLOW_MS = 300;

function swallow(e: MouseEvent): void {
  e.preventDefault();
  e.stopPropagation();
  unswallow();
}

/** The person pressed again, or the button-up's click came: clicks are theirs again. */
function unswallow(): void {
  window.removeEventListener("click", swallow, true);
  window.removeEventListener("pointerdown", unswallow, true);
}

type Out = { project: ProjectId; paths: string[] };
type Armed = Out & { started: () => void; fail: (message: string) => void; done: () => void };

class FilesOut {
  /** The drag that is out, with its project paths. */
  current = $state<Out | null>(null);
  private armed: Armed | null = null;
  /** The last drag's fail, for a refusal the app sends once the drag should have started. */
  private failLast: ((message: string) => void) | null = null;
  private clear: ReturnType<typeof setTimeout> | undefined;
  private heard = new WeakSet<object>();
  private copied: Out | null = null;
  private watchingCopies = false;

  /**
   * Arms a drag of the project paths `paths` for the button that went down
   * in `event`: the app starts it if the pointer moves, and `started` runs
   * then. `fail` gets the app's words if it refuses and the person does drag.
   * Returns false, leaving the page's own drag to work, where the app cannot.
   */
  arm(
    event: PointerEvent,
    transport: Transport,
    project: ProjectId,
    paths: string[],
    started: () => void,
    fail: (message: string) => void,
  ): boolean {
    const out = transport.filesOut;
    if (!out || paths.length === 0) return false;
    // A right click, or Control-click (the menu on a Mac), drags nothing.
    if (event.button !== 0 || event.ctrlKey) return true;
    if (!this.heard.has(out)) {
      this.heard.add(out);
      out.onDragOut((phase) => {
        if (phase === "start") this.started();
        else if (phase === "end") this.ended();
        else this.failLast?.(phase.failed);
      });
    }
    this.armed?.done();
    const from = { x: event.clientX, y: event.clientY };
    let refused: string | null = null;
    const moved = (e: PointerEvent) => {
      if (refused === null || Math.hypot(e.clientX - from.x, e.clientY - from.y) < SLOP) return;
      fail(refused);
      done();
    };
    const done = () => {
      if (this.armed === armed) this.armed = null;
      window.removeEventListener("pointermove", moved, true);
      window.removeEventListener("pointerup", done, true);
      window.removeEventListener("pointercancel", done, true);
    };
    const armed: Armed = { project, paths, started, fail, done };
    this.armed = armed;
    this.failLast = fail;
    window.addEventListener("pointermove", moved, true);
    window.addEventListener("pointerup", done, true);
    window.addEventListener("pointercancel", done, true);
    out.dragOut(project, paths).catch((err: unknown) => {
      // Said only if the person drags: a click on a row is not a drag.
      refused = err instanceof Error ? err.message : String(err);
    });
    return true;
  }

  /**
   * Puts the files at `paths` on the clipboard as files (`FilesOut.copyFiles`)
   * and remembers them, so a paste back into Ovra takes them as project files.
   */
  async copy(transport: Transport, project: ProjectId, paths: string[]): Promise<void> {
    const out = transport.filesOut;
    if (!out) throw new Error("Copying files needs the desktop app.");
    await out.copyFiles(project, paths);
    this.copied = { project, paths };
    if (this.watchingCopies) return;
    this.watchingCopies = true;
    // Anything else copied (here, or in another app the person switched to) replaces them.
    const forget = () => (this.copied = null);
    window.addEventListener("blur", forget);
    document.addEventListener("copy", forget, true);
    document.addEventListener("cut", forget, true);
  }

  /** The files of `project` that Ovra put on the clipboard, while it still holds them. */
  pastable(project: ProjectId): string[] | null {
    return this.copied?.project === project ? this.copied.paths : null;
  }

  /** The drag that a drop onto the window belongs to, if any. */
  own(): Out | null {
    return this.current;
  }

  private started(): void {
    const armed = this.armed;
    armed?.done();
    if (!armed) return;
    clearTimeout(this.clear);
    this.current = { project: armed.project, paths: armed.paths };
    // The app hands the window the button-up the drag took, when it is
    // over: the click that makes is not the person's.
    window.addEventListener("click", swallow, true);
    window.addEventListener("pointerdown", unswallow, true);
    armed.started();
  }

  private ended(): void {
    clearTimeout(this.clear);
    this.clear = setTimeout(() => (this.current = null), LATE_DROP_MS);
    setTimeout(unswallow, SWALLOW_MS);
  }
}

export const filesOut = new FilesOut();
