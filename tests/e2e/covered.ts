// Floating buttons over a conversation must never cover words: the owner saw
// the Reply arrow over a line's end twice (2026-12-07). Since 2026-12-08 a
// message's own toolbar (time, Copy, React, Reply) is a solid bar drawn over
// that message's top right corner, taking no room of its own: it may lie over
// the end of that message's first line, never over another message's words,
// and over a short message's none. `coveredWords` runs in the page: it lists
// each line of words under `root` that one of the shown buttons matching
// `buttons` overlaps; with `own`, words of the message (`data-copy-message`)
// a toolbar sits in do not count. Words that are only read out (clipped to
// nothing) and the buttons' own labels are left out.

export function coveredWords(root: Element, { buttons, own = false }: { buttons: string; own?: boolean }): string[] {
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
        const bar = button.closest('[data-testid="message-bar"]');
        if (own && bar?.closest("[data-copy-message]")?.contains(parent)) continue;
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
