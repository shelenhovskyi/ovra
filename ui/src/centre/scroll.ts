// Where the centre's body was scrolled, per place ("coordinator" or a task),
// while the window is open (docs/specs/redesign-list.md: per-task memory keeps
// the scroll). A place seen for the first time starts at the top.

const tops = new Map<string, number>();

/** The kept scroll of `place`, 0 when there is none. */
export function keptTop(place: string): number {
  return tops.get(place) ?? 0;
}

/** Keeps `node`'s scroll for `place`, and puts it back when the place changes or comes back. */
export function keepPlace(node: HTMLElement, place: string) {
  let current = place;
  const save = () => {
    tops.set(current, node.scrollTop);
  };
  const restore = () => {
    node.scrollTop = keptTop(current);
  };
  node.addEventListener("scroll", save, { passive: true });
  restore();
  return {
    update(next: string) {
      if (next === current) return;
      current = next;
      restore();
    },
    destroy() {
      node.removeEventListener("scroll", save);
    },
  };
}
