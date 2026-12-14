// What a failed check's output shows first (owner, 2026-12-14: "the details
// say nothing, where do I see why it failed?"): the lines that name what
// failed, wherever they are in the log, then its end. The person's row and
// "Ask the agent to fix it" read the same lines.

import { plainLog } from "../inbox/describe";

/** How many of the last lines show before "Show all". */
export const TAIL = 20;

/** At most this many earlier lines that name a failure show above the end. */
const MARKED = 12;

/** Words runners print on the line of a failed test or an error. */
const FAILS =
  /\bFAIL(?:ED|URE|S)?\b|(?<!\b0 )\bfailed\b|\bfailures?:|\bpanicked\b|\berror(?:\[[A-Za-z0-9]+\])?:|\bError\b|AssertionError|✗|✕|×|\bnot ok\b/;

/** The output as plain lines: no colour codes or other control characters. */
export function plainLines(lines: readonly string[]): string[] {
  return lines.length === 0 ? [] : plainLog([...lines]).split("\n");
}

/** Whether `lines` hold more than `outputLines` shows of them. */
export function cutShort(lines: readonly string[], tail = TAIL): boolean {
  return lines.length > tail;
}

/** Whether a line names a failure. */
export function failureLine(line: string): boolean {
  return FAILS.test(line);
}

/**
 * The lines to read first: the last `tail` lines and, above them, the
 * earlier lines that name a failure (the latest ones), `…` between when any
 * line was left out. All of them when they fit.
 */
export function outputLines(lines: readonly string[], tail = TAIL): string[] {
  if (lines.length <= tail) return [...lines];
  const end = lines.length - tail;
  const marked = lines.slice(0, end).filter(failureLine).slice(-MARKED);
  return [...marked, "…", ...lines.slice(end)];
}
