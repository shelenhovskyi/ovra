// How long something has waited or worked, in the board's words: "9 min",
// "1 h", "3 days" (docs/specs/redesign-board.md, Appendix A rule 4). One
// place for every card, sheet header and list that says "waiting 9 min".

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/** A moment ahead, short: "18:40" today, "tomorrow 18:40", or "Fri 18:40" within the week; this computer's time. */
export function aheadText(ms: number, now: number): string {
  const at = new Date(ms);
  const time = at.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
  const day = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const days = Math.round((day(at) - day(new Date(now))) / DAY);
  if (days <= 0) return time;
  if (days === 1) return `tomorrow ${time}`;
  return `${at.toLocaleDateString("en-GB", { weekday: "short" })} ${time}`;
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
