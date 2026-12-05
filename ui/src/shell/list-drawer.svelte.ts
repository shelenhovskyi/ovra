// The task list in a narrow window (a laptop at 400% zoom, 320 CSS px):
// it no longer takes a column, which left the task 40 px. It lies in a
// drawer over the centre instead, opened by "Tasks" in the top bar and
// closed by choosing a task or Escape (accessibility round, LV-2; WCAG 1.4.10).

/** Narrower than this, the list is a drawer. Kept in step with the CSS in ListShell and TopBar. */
export const DRAWER_BELOW = 760;

class ListDrawer {
  /** The window is narrow enough for the drawer. */
  narrow = $state(false);
  /** The drawer is open (only while narrow). */
  open = $state(false);

  /** Follows the window's width; returns the stop. */
  watch(): () => void {
    if (typeof matchMedia !== "function") return () => {};
    const query = matchMedia(`(max-width: ${DRAWER_BELOW}px)`);
    const update = (): void => {
      this.narrow = query.matches;
      if (!this.narrow) this.open = false;
    };
    update();
    query.addEventListener("change", update);
    return () => query.removeEventListener("change", update);
  }

  toggle(): void {
    this.open = this.narrow && !this.open;
  }

  close(): void {
    this.open = false;
  }
}

export const listDrawer = new ListDrawer();
