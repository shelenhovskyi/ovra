// Lines an agent added that look like keys or passwords (`review.warnings`,
// kind `key`): one warm line before Keep or Upload, never a block. The
// core says what a line looks like ("an AWS key"), never the key itself.
import type { Hunk, ReviewId, ReviewWarning } from "../lib/protocol";
import { parseHunks } from "./hunks";

export type KeyPlace = { id: ReviewId; path: string; line: number; looks: string };

/** The key warnings of each item, in order; other warnings are not these. */
export function keyPlaces(byItem: readonly { id: ReviewId; warnings: readonly ReviewWarning[] }[]): KeyPlace[] {
  return byItem.flatMap(({ id, warnings }) =>
    warnings.flatMap((w) =>
      w.kind === "key" && w.line !== undefined ? [{ id, path: w.path, line: w.line, looks: w.text ?? "a key" }] : [],
    ),
  );
}

/** "config.ts:12 looks like an AWS key" for one place. */
export function placeLine(place: KeyPlace): string {
  const name = place.path.split("/").pop() ?? place.path;
  return `${name}:${place.line} looks like ${place.looks}`;
}

/** The one line: the place itself, or "3 places look like keys". */
export function keysHeadline(places: readonly KeyPlace[]): string | null {
  const [first] = places;
  if (!first) return null;
  return places.length === 1 ? placeLine(first) : `${places.length} places look like keys`;
}

/** The hunk of `patch` that added line `line` (from 1, the agent's version), for `review.discard_hunk`. */
export function hunkAdding(patch: string, line: number): Hunk | null {
  const found = parseHunks(patch).find((h) => h.lines.some((l) => l.kind === "added" && l.new === line));
  return found?.hunk ?? null;
}
