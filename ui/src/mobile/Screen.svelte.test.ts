import { createRawSnippet, flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import Screen from "./Screen.svelte";

afterEach(() => {
  document.body.innerHTML = "";
});

const html = (text: string) => createRawSnippet(() => ({ render: () => text }));

it("opens a conversation at the first card that waits for the person, else at its end", () => {
  const log = `<div><p style="height:900px">earlier</p><article data-testid="question">Which?</article><p style="height:900px">later</p></div>`;
  const open = (start?: (inner: HTMLElement) => HTMLElement | null) => {
    const app = mount(Screen, {
      target: document.body,
      props: { top: html("<p>Top</p>"), children: html(log), stick: true, start },
    });
    flushSync();
    const body = document.querySelector<HTMLElement>("[data-testid=screen-body]") as HTMLElement;
    const card = document.querySelector<HTMLElement>("[data-testid=question]") as HTMLElement;
    return { app, body, card };
  };
  // jsdom lays nothing out: from the end, where the log opens, the card stands 900 px up.
  // The log scrolls from its end (kit/end-box.ts): 0 at the end, negative above it.
  const rect = vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
    return { top: this.matches("[data-testid=question]") ? -900 : 0 } as DOMRect;
  });
  try {
    const waits = open((inner) => inner.querySelector("[data-testid=question]"));
    expect(waits.card).not.toBeNull();
    expect(waits.body.scrollTop).toBe(-900);
    unmount(waits.app);
    // Nothing waits: it opens at its end, as before.
    const none = open((inner) => inner.querySelector("[data-testid=approval]"));
    expect(none.body.scrollTop).toBe(0);
    expect(getComputedStyle(none.body).flexDirection).toBe("column-reverse");
    unmount(none.app);
  } finally {
    rect.mockRestore();
  }
});
