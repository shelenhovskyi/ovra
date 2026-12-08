// A gentle wash over a panel that is already open, when the person asks for
// it again (owner, 2026-12-08): a press on the row of the chat they already
// see shows where it is instead of doing nothing. Calm motion: one soft
// accent ring and tint that fade out; none when the person asked for less motion.

import { duration, easing } from "./motion";

const ON =
  "inset 0 0 0 2px color-mix(in oklab, var(--accent) 45%, transparent), inset 0 0 0 100vmax color-mix(in oklab, var(--accent) 7%, transparent)";
const OFF = "inset 0 0 0 2px transparent, inset 0 0 0 100vmax transparent";

/** Washes `panel` once; nothing when it is missing or motion is off. */
export function flash(panel: Element | null | undefined): void {
  const ms = duration("--dur-3");
  if (!panel || ms === 0 || typeof panel.animate !== "function") return;
  panel.animate([{ boxShadow: ON }, { boxShadow: OFF }], { duration: ms * 3, easing: easing() });
}
