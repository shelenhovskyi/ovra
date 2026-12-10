import { expect, it } from "vitest";
import type { CoordinatorEntry } from "../lib/protocol";
import { archivedSince } from "./archived";

it("acts once on what the Coordinator archived, never on what it only stopped", () => {
  const entries: CoordinatorEntry[] = [
    {
      id: 2,
      at_ms: 2,
      kind: "closed",
      reply_to: 1,
      sessions: ["s1"],
      archived: true,
    },
    { id: 4, at_ms: 4, kind: "closed", reply_to: 3, sessions: ["s2"] },
    {
      id: 6,
      at_ms: 6,
      kind: "closed",
      reply_to: 5,
      sessions: ["s3", "s1"],
      archived: true,
    },
  ];
  expect(archivedSince(entries, 0)).toEqual({
    sessions: ["s1", "s3"],
    last: 6,
  });
  expect(archivedSince(entries, 2)).toEqual({
    sessions: ["s3", "s1"],
    last: 6,
  });
  expect(archivedSince(entries, 6)).toBeNull();
});
