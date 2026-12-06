// Quiet hours as the phone shows them: minutes after midnight to "HH:MM"
// for a time field, and back.

/** `minutes` after midnight as "HH:MM". */
export function clock(minutes: number): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(Math.floor(minutes / 60))}:${pad(minutes % 60)}`;
}

/** "HH:MM" as minutes after midnight; null for anything else. */
export function minutes(clock: string): number | null {
  const m = /^(\d{2}):(\d{2})$/.exec(clock);
  if (!m) return null;
  const [h, min] = [Number(m[1]), Number(m[2])];
  return h < 24 && min < 60 ? h * 60 + min : null;
}
