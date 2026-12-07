// Floating buttons over a conversation (Reply beside a list item, Copy and
// Reply over an answer's corner) must never cover words: the owner saw the
// Reply arrow over a line's end twice (2026-12-07). `coveredWords` runs in
// the page: it lists each line of words under `root` that one of the shown
// buttons matching `buttons` overlaps. Words that are only read out (clipped
// to nothing) and the buttons' own labels are left out.

export function coveredWords(root: Element, buttons: string): string[] {
  const shown = [...document.querySelectorAll<HTMLElement>(buttons)].filter((el) => {
    const r = el.getBoundingClientRect();
    return Number(getComputedStyle(el).opacity) > 0 && r.width > 0 && r.height > 0;
  });
  const readOnly = (el: Element): boolean => {
    for (let a: Element | null = el; a && a !== root; a = a.parentElement)
      if (getComputedStyle(a).clipPath !== "none" || a.matches(buttons)) return true;
    return false;
  };
  const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const hits: string[] = [];
  for (let node = walk.nextNode(); node; node = walk.nextNode()) {
    const text = node.textContent?.trim() ?? "";
    const parent = node.parentElement;
    if (!text || !parent || !parent.checkVisibility() || readOnly(parent)) continue;
    const range = document.createRange();
    range.selectNodeContents(node);
    for (const line of range.getClientRects()) {
      for (const button of shown) {
        const b = button.getBoundingClientRect();
        const across = Math.min(line.right, b.right) - Math.max(line.left, b.left);
        const down = Math.min(line.bottom, b.bottom) - Math.max(line.top, b.top);
        if (across > 0.5 && down > 0.5)
          hits.push(
            `${button.dataset.testid ?? button.className} over "${text.slice(0, 30)}" in <${parent.tagName.toLowerCase()}>`,
          );
      }
    }
  }
  return hits;
}
