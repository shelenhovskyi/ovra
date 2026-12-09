// One flash for a thing the person asks for while it is already on screen
// (owner, 2026-12-08, 2026-12-09): a press on the row of the chat they
// already see, a running task picked again, a report the Coordinator links
// to. It shows where the thing is instead of doing nothing. Calm motion: it
// comes on quickly, holds, and fades slowly, 1.6 s in all, the same rhythm as
// a quoted passage (`.quoted-flash` in theme.css). With reduced motion it
// shows for the same time and goes without fading.

import { motionReduced } from "./motion";

/** How long a flash lasts; `.quoted-flash` in theme.css keeps the same. */
export const FLASH_MS = 1600;

const WASH =
  "inset 0 0 0 2px color-mix(in oklab, var(--accent) 50%, transparent), inset 0 0 0 100vmax color-mix(in oklab, var(--accent) 8%, transparent)";

/** Panels a wash placed, with the inline position each had before. */
const moved = new WeakMap<HTMLElement, string>();

/**
 * Washes a whole panel once. The wash is a layer over the panel's content, so the content's own
 * background cannot hide it (the centre's conversation draws one and did, 2026-12-09). Nothing when the
 * panel is missing or the Web Animations API is.
 */
export function flash(panel: Element | null | undefined): void {
  if (!(panel instanceof HTMLElement)) return;
  const wash = document.createElement("div");
  if (typeof wash.animate !== "function") return;
  panel.querySelector(":scope > [data-flash]")?.remove();
  wash.dataset.flash = "";
  wash.setAttribute("aria-hidden", "true");
  Object.assign(wash.style, {
    position: "absolute",
    inset: "0",
    zIndex: "20",
    pointerEvents: "none",
    borderRadius: "inherit",
    boxShadow: WASH,
  });
  // The wash covers the panel itself, not whatever the panel is placed in; a static panel is placed for the while.
  if (!moved.has(panel) && getComputedStyle(panel).position === "static") {
    moved.set(panel, panel.style.position);
    panel.style.position = "relative";
  }
  panel.append(wash);
  const frames = motionReduced()
    ? [{ opacity: 1 }, { opacity: 0 }]
    : [
        { opacity: 0, easing: "ease-out" },
        { opacity: 1, offset: 0.12 },
        { opacity: 1, offset: 0.4, easing: "ease-in-out" },
        { opacity: 0 },
      ];
  const run = wash.animate(frames, { duration: FLASH_MS, easing: motionReduced() ? "steps(1, end)" : "linear" });
  const done = (): void => {
    if (!wash.isConnected) return;
    wash.remove();
    const before = moved.get(panel);
    if (before === undefined) return;
    moved.delete(panel);
    panel.style.position = before;
  };
  run.addEventListener?.("finish", done);
  run.addEventListener?.("cancel", done);
}

/** Marks a passage inside a panel (a message, a list item) the same way, by its `.quoted-flash` class. */
export function flashPassage(el: HTMLElement): void {
  el.classList.remove("quoted-flash");
  void el.offsetWidth;
  el.classList.add("quoted-flash");
  el.addEventListener("animationend", () => el.classList.remove("quoted-flash"), { once: true });
}
