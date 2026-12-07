// The buttons of each code block in rendered Markdown (agents' answers, the
// Markdown viewer). The renderers put each `<pre>` in a frame
// (`frameCodeBlocks`); the buttons are added to the page afterwards
// (`addCopyButtons`), never through the sanitized HTML. Copy stays in the
// block's corner. A block of plain text (no language, or text / Markdown)
// wraps its lines; a block of code keeps them, and when it holds more than
// its box shows, "Show all" under it wraps its lines and drops its height
// limit: nobody has to scroll a block sideways to read it (owner, 2026-12-07).

import { announce } from "../kit/announce.svelte";

/** How long the button says "Copied" (ms). */
const COPIED_MS = 1500;

/** Fence languages that hold words, not code: their lines wrap. */
const PLAIN = new Set(["text", "txt", "plain", "plaintext", "md", "markdown"]);

/** Wraps each `<pre>` under `body` in a `div.md-code` frame; a plain-text block's frame wraps its lines. */
export function frameCodeBlocks(body: HTMLElement): void {
  for (const pre of body.querySelectorAll("pre")) {
    const frame = pre.ownerDocument.createElement("div");
    frame.className = "md-code";
    const language = /(?:^|\s)language-(\S+)/.exec(pre.querySelector("code")?.className ?? "")?.[1];
    if (language === undefined || PLAIN.has(language.toLowerCase())) frame.dataset.wrap = "";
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
    addShowAll(frame);
  }
}

/**
 * Gives `frame` a "Show all" button under its block, shown while the block
 * holds more than its box shows (it is measured whenever its box changes) or
 * is open.
 */
function addShowAll(frame: HTMLElement): void {
  const pre = frame.querySelector<HTMLElement>(":scope > pre");
  if (!pre || pre.classList.contains("diagram") || typeof ResizeObserver === "undefined") return;
  const button = document.createElement("button");
  button.type = "button";
  button.className = "btn quiet sm code-all";
  button.textContent = "Show all";
  button.ariaExpanded = "false";
  button.dataset.findSkip = "";
  button.onclick = () => {
    const open = !("open" in frame.dataset);
    if (open) frame.dataset.open = "";
    else delete frame.dataset.open;
    button.textContent = open ? "Show less" : "Show all";
    button.ariaExpanded = String(open);
  };
  frame.append(button);
  // One observer per block: it goes away with the block.
  new ResizeObserver(() => {
    const more = pre.scrollWidth > pre.clientWidth + 1 || pre.scrollHeight > pre.clientHeight + 1;
    if (more) frame.dataset.more = "";
    else delete frame.dataset.more;
  }).observe(pre);
}
