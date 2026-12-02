// What a screen reader is told about changes it cannot see: the count of
// "Needs you", a card that moved, an Undo. `Announcer.svelte` reads it out.

/** The last message; `count` tells two equal messages apart, so both are read. */
export const announced = $state({ text: "", count: 0 });

/** When the window last said something, here or through a live region of its own (`spoke`). */
let saidAt = Number.NEGATIVE_INFINITY;

/**
 * Has screen readers read `text` when they are next free. With
 * `unlessSaidWithin`, a message that only repeats news is left out when
 * something was said in the last that many milliseconds: one action, one
 * announcement.
 */
export function announce(text: string, options: { unlessSaidWithin?: number } = {}): void {
  const now = Date.now();
  if (options.unlessSaidWithin !== undefined && now - saidAt < options.unlessSaidWithin) return;
  saidAt = now;
  announced.text = text;
  announced.count += 1;
}

/** A live region other than the announcer just spoke. */
export function spoke(): void {
  saidAt = Date.now();
}
