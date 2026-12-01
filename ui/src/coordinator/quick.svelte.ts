// Whether the `Mod+N` "Tell the Coordinator" box is open over the current
// task. The window's Esc (`escapeInnermost` in keys/board-commands.ts) closes
// it first: pass `() => quickBox.close()` as its `closeBox`.

class QuickBox {
  open = $state(false);

  show(): void {
    this.open = true;
  }

  /** Closes the box and keeps the draft; false when it was not open. */
  close(): boolean {
    if (!this.open) return false;
    this.open = false;
    return true;
  }
}

export const quickBox = new QuickBox();
