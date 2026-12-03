// Usage displays the person turned on in Settings > Extras: how full a
// task's context is (a ring by its model word, amber from 70%) and how much
// of the plan's usage windows is used (a quiet word only near a limit).

import type { PlanWindow, TurnUsage } from "../lib/protocol";

/** From here the ring turns amber and says its number. */
export const CONTEXT_WARN = 70;
/** From here the plan's word shows in a task. */
const PLAN_WARN = 80;

/** How full the context is after the last turn, in percent; null when the agent did not say. */
export function contextPercent(usage: TurnUsage | undefined): number | null {
  const used = usage?.context_tokens;
  const window = usage?.context_window;
  if (used === undefined || window === undefined || window <= 0) return null;
  return Math.min(100, Math.round((used / window) * 100));
}

const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const two = (n: number) => String(n).padStart(2, "0");

/** When a window resets, in local time: "18:40" within a day, else "Mon 09:00". */
export function resetWord(ms: number, now: number = Date.now()): string {
  const at = new Date(ms);
  const clock = `${two(at.getHours())}:${two(at.getMinutes())}`;
  return ms - now < 24 * 3600_000 ? clock : `${DAYS[at.getDay()]} ${clock}`;
}

/** "5 hours: 42%, resets 18:40". */
export function planLine(window: PlanWindow, now: number = Date.now()): string {
  const resets = window.resets_at_ms === undefined ? "" : `, resets ${resetWord(window.resets_at_ms, now)}`;
  return `${window.name}: ${window.used_percent}%${resets}`;
}

/** The task's quiet word near a limit, from the fullest window: "Limit 86% · resets 18:40"; null below it. */
export function planWord(windows: readonly PlanWindow[], now: number = Date.now()): string | null {
  const fullest = windows.reduce<PlanWindow | null>(
    (most, w) => (most === null || w.used_percent > most.used_percent ? w : most),
    null,
  );
  if (fullest === null || fullest.used_percent < PLAN_WARN) return null;
  const resets = fullest.resets_at_ms === undefined ? "" : ` · resets ${resetWord(fullest.resets_at_ms, now)}`;
  return `Limit ${fullest.used_percent}%${resets}`;
}
