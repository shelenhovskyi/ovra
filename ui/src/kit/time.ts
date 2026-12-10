// How long something has waited or worked, in the board's words: "9 min",
// "1 h", "3 days" (docs/specs/redesign-board.md, Appendix A rule 4). One
// place for every card, sheet header and list that says "waiting 9 min".

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/**
 * The formats, made once: `toLocaleDateString` with options builds a new one on every call, and a
 * conversation's tooltips called it for each message each time it opened (tests/e2e/ux/switch.ts).
 */
const TIME = new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit" });
const WEEKDAY = new Intl.DateTimeFormat("en-GB", { weekday: "short" });
const DAY_MONTH = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short" });
const FULL_DATE = new Intl.DateTimeFormat("en-GB", {
  weekday: "short",
  day: "numeric",
  month: "short",
  year: "numeric",
});

/** A moment ahead, short: "18:40" today, "tomorrow 18:40", or "Fri 18:40" within the week; this computer's time. */
export function aheadText(ms: number, now: number): string {
  const at = new Date(ms);
  const time = TIME.format(at);
  const day = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const days = Math.round((day(at) - day(new Date(now))) / DAY);
  if (days <= 0) return time;
  if (days === 1) return `tomorrow ${time}`;
  return `${WEEKDAY.format(at)} ${time}`;
}

/** A span in one rounded-down unit; under a minute is "under 1 min". */
export function span(ms: number): string {
  if (ms < MINUTE) return "under 1 min";
  if (ms < HOUR) return `${Math.floor(ms / MINUTE)} min`;
  if (ms < DAY) return `${Math.floor(ms / HOUR)} h`;
  const days = Math.floor(ms / DAY);
  return days === 1 ? "1 day" : `${days} days`;
}

/** `4s`, `2m 05s`. */
export function elapsed(ms: number): string {
  const s = Math.floor(ms / 1000);
  return s < 60 ? `${s}s` : `${Math.floor(s / 60)}m ${String(s % 60).padStart(2, "0")}s`;
}

/** A moment past as Claude's own app says it: "now", "17m ago", "3h ago" within the day, then as `pastText`. */
export function agoText(ms: number, now: number): string {
  const gone = now - ms;
  if (gone < MINUTE) return "now";
  if (gone < HOUR) return `${Math.floor(gone / MINUTE)}m ago`;
  if (new Date(ms).toDateString() === new Date(now).toDateString()) return `${Math.floor(gone / HOUR)}h ago`;
  return pastText(ms, now);
}

/** A moment past, short: "16:48" today, "yesterday 16:48", "Mon 16:48" within the week, else "3 Dec 16:48"; this computer's time. */
export function pastText(ms: number, now: number): string {
  const at = new Date(ms);
  const time = TIME.format(at);
  const day = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const days = Math.round((day(new Date(now)) - day(at)) / DAY);
  if (days <= 0) return time;
  if (days === 1) return `yesterday ${time}`;
  if (days < 7) return `${WEEKDAY.format(at)} ${time}`;
  return `${DAY_MONTH.format(at)} ${time}`;
}

/** A moment in full, for a tooltip: "Tue, 8 Dec 2026, 16:48". */
export function fullText(ms: number): string {
  const at = new Date(ms);
  const date = FULL_DATE.format(at);
  return `${date}, ${TIME.format(at)}`;
}
