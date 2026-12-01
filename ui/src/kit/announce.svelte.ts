// What a screen reader is told about changes it cannot see: the count of
// "Needs you", a card that moved, an Undo. `Announcer.svelte` reads it out.

/** The last message; `count` tells two equal messages apart, so both are read. */
export const announced = $state({ text: "", count: 0 });

/** Has screen readers read `text` when they are next free. */
export function announce(text: string): void {
  announced.text = text;
  announced.count += 1;
}
