// A Copy button on each code block of rendered Markdown (agents' answers,
// the Markdown viewer). The renderers put each `<pre>` in a frame
// (`frameCodeBlocks`), so the button stays in the block's corner while the
// code scrolls under it; the button is added to the page afterwards
// (`addCopyButtons`), never through the sanitized HTML.

import { announce } from "../kit/announce.svelte";

/** How long the button says "Copied" (ms). */
const COPIED_MS = 1500;

/** Wraps each `<pre>` under `body` in a `div.md-code` frame. */
export function frameCodeBlocks(body: HTMLElement): void {
  for (const pre of body.querySelectorAll("pre")) {
    const frame = pre.ownerDocument.createElement("div");
    frame.className = "md-code";
    pre.replaceWith(frame);
    frame.append(pre);
  }
}

/** Gives each code frame under `root` that has none a Copy button for the whole block's text. */
export function addCopyButtons(root: HTMLElement): void {
  for (const frame of root.querySelectorAll<HTMLElement>(".md-code")) {
    if (frame.querySelector(":scope > .code-copy")) continue;
    const button = document.createElement("button");
    button.type = "button";
    // The app's own small secondary button (kit/buttons.css): opaque over the code.
    button.className = "btn sm code-copy";
    button.textContent = "Copy";
    button.dataset.findSkip = "";
    let timer: ReturnType<typeof setTimeout> | undefined;
    button.onclick = () => {
      const text = (frame.querySelector("pre")?.textContent ?? "").replace(/\n$/, "");
      void navigator.clipboard?.writeText(text).then(() => {
        button.textContent = "Copied";
        button.dataset.copied = "";
        announce("Copied");
        clearTimeout(timer);
        timer = setTimeout(() => {
          button.textContent = "Copy";
          delete button.dataset.copied;
        }, COPIED_MS);
      });
    };
    frame.append(button);
  }
}
