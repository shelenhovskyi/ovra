// How long something has waited or worked, in the board's words: "9 min",
// "1 h", "3 days" (docs/specs/redesign-board.md, Appendix A rule 4). One
// place for every card, sheet header and list that says "waiting 9 min".

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/** A span in one rounded-down unit; under a minute is "under 1 min". */
export function span(ms: number): string {
  if (ms < MINUTE) return "under 1 min";
  if (ms < HOUR) return `${Math.floor(ms / MINUTE)} min`;
  if (ms < DAY) return `${Math.floor(ms / HOUR)} h`;
  const days = Math.floor(ms / DAY);
  return days === 1 ? "1 day" : `${days} days`;
}
