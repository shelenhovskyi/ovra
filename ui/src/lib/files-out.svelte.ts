// Project files dragged out of the window as real files (`Transport.filesOut`).
// Once a native drag starts the page sees no drag events of its own: a drop
// back onto the window comes through `onDrop` like a file from Finder. While
// one of our drags is out, or just after it ended (the app reports the end
// before the drop), a drop is that drag's, so the areas that took the page's
// own drag (the tree's move, the task box's @ context) still take it.

import type { ProjectId } from "./protocol";
import type { Transport } from "./transport";

/** How long after its end a drop still belongs to our drag, in ms. */
const LATE_DROP_MS = 1000;

type Out = { project: ProjectId; paths: string[] };

class FilesOut {
  /** The drag that is out, with its project paths. */
  current = $state<Out | null>(null);
  private clear: ReturnType<typeof setTimeout> | undefined;
  private heard = new WeakSet<object>();

  /**
   * Turns the page's `dragstart` of the project paths `paths` into a drag of
   * the files themselves; `fail` gets the app's words when it refuses.
   * Returns false, leaving the page's drag alone, where the app cannot.
   */
  start(
    event: DragEvent,
    transport: Transport,
    project: ProjectId,
    paths: string[],
    fail: (message: string) => void,
  ): boolean {
    const out = transport.filesOut;
    if (!out || paths.length === 0) return false;
    event.preventDefault();
    if (!this.heard.has(out)) {
      this.heard.add(out);
      out.onDragOutEnd(() => this.ended());
    }
    clearTimeout(this.clear);
    const drag = { project, paths };
    this.current = drag;
    out.dragOut(project, paths).catch((err: unknown) => {
      if (this.current === drag) this.current = null;
      fail(err instanceof Error ? err.message : String(err));
    });
    return true;
  }

  /** The drag that a drop onto the window belongs to, if any. */
  own(): Out | null {
    return this.current;
  }

  private ended(): void {
    clearTimeout(this.clear);
    this.clear = setTimeout(() => (this.current = null), LATE_DROP_MS);
  }
}

export const filesOut = new FilesOut();
