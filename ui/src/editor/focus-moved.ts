/**
 * Whether the person moved focus on while a file was on its way: `before` is
 * what had focus when the file was asked for, `now` what has it once the file
 * is ready to show. A file that loads late (a search result, a definition in
 * another file) then leaves focus where the person took it, such as a field
 * they type in or a button they are about to press, instead of taking it
 * back. Focus lost to the page (the element that had it went away) does not
 * count: the file takes focus then.
 */
export function focusMoved(before: Element | null, now: Element | null, editor: Element | undefined): boolean {
  return !!now && now !== before && now !== document.body && !editor?.contains(now);
}
