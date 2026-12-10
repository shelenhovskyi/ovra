// Headers that scroll away with what they head. A panel, dialog or card that
// scrolls keeps its title and its Close or Hide button in place and scrolls
// only the part below (the owner's Mac build, 2026-12-01, more than once).
// `scrollingHeaders` runs in the page: it lists every title (h1, h2) and
// Close/Hide button that sits at the top of a scrolling box instead of
// above it. Documents the person reads (Markdown, code, transcripts) are
// content, not chrome, and are left out, as is a card's Hide in a list.

/** One header found inside the box that scrolls it. */
export type ScrollingHeader = { header: string; scroller: string };

export function scrollingHeaders(within: string | null): ScrollingHeader[] {
  const root = within ? document.querySelector(within) : document.body;
  if (!root) return [];
  const label = (el: Element): string => {
    const id = el.getAttribute("data-testid") ?? el.getAttribute("aria-label");
    const text = (el.textContent ?? "").replace(/\s+/g, " ").trim().slice(0, 30);
    const cls = [...el.classList].filter((c) => !c.startsWith("svelte-")).join(".");
    return `${el.tagName.toLowerCase()}${cls ? `.${cls}` : ""}${id ? ` [${id}]` : ""}${text ? ` "${text}"` : ""}`;
  };
  // How far a box is scrolled from its top; a conversation that keeps its end (kit/end-box) counts from its end.
  const fromTop = (el: Element): number =>
    (el as HTMLElement).style?.flexDirection === "column-reverse"
      ? el.scrollTop + el.scrollHeight - el.clientHeight
      : el.scrollTop;
  const scrolls = (el: Element): boolean => /auto|scroll/.test(getComputedStyle(el).overflowY);
  // Content, not chrome: documents, and an empty state's headline in the body.
  const content = "[data-content], section.empty, .markdown, .cm-editor, .xterm, [role=log], [role=document], article";
  const found: ScrollingHeader[] = [];
  const headers = root.querySelectorAll<HTMLElement>("h1, h2, button");
  for (const header of headers) {
    const r = header.getBoundingClientRect();
    // Shown, and not a visually hidden heading for screen readers.
    if (r.width <= 1 || r.height <= 1 || getComputedStyle(header).clipPath !== "none") continue;
    // A Close button, or a Hide beside a title (a card's Hide beside its h3 is the card's).
    if (header.tagName === "BUTTON") {
      const name = header.getAttribute("aria-label") ?? header.textContent?.trim() ?? "";
      const titled = header.parentElement?.querySelector(":scope > h1, :scope > h2") != null;
      if (!/^close\b/i.test(name) && !(/^hide\b/i.test(name) && titled)) continue;
    }
    // A tab's own Close button scrolls with its tab strip, as it should.
    if (header.closest(content) || header.closest("[role=tab], [role=tablist]")) continue;
    // The nearest box that scrolls it, unless it or something on the way is sticky.
    let scroller: Element | null = null;
    for (let el: Element | null = header; el && el !== document.body; el = el.parentElement) {
      if (getComputedStyle(el).position === "sticky") break;
      // A box that only scrolls in a window too short for its view, which pins its own title.
      if (scrolls(el) && !el.hasAttribute("data-scroll-fallback")) {
        scroller = el;
        break;
      }
    }
    if (!scroller) continue;
    // A header is at the top: nothing but other headers above it in the box.
    const top = r.top - scroller.getBoundingClientRect().top + fromTop(scroller);
    if (top < 72) found.push({ header: label(header), scroller: label(scroller) });
  }
  return found;
}
