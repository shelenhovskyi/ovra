import { expect, it } from "vitest";
import type { ReviewItem } from "../lib/protocol";
import type { Need } from "./queue";
import { rowText, waited } from "./rows";

const need = (what: Partial<Need> & Pick<Need, "kind" | "what">): Need =>
  ({ key: "k", lead: "s1", session: "s1", task: null, since: null, ...what }) as Need;

it("says what waits in one line, with the task's word", () => {
  expect(
    rowText(need({ kind: "approval", what: "site", ask: { page: "p", session: "s1", origin: "https://a.test" } })),
  ).toEqual({
    word: "wants-approval",
    line: "Wants to open https://a.test",
  });
  expect(rowText(need({ kind: "question", what: "plan" }))).toEqual({
    word: "asks-you",
    line: "Its plan waits for your approval",
  });
  expect(rowText(need({ kind: "failed", what: "setup", message: "exit 1" })).word).toBe("setup-failed");
  expect(rowText(need({ kind: "failed", what: "failed", message: "exit 1" })).word).toBe("stopped");
  const review = { files: [], check: { state: "failed", command: "just check" } } as unknown as ReviewItem;
  expect(rowText(need({ kind: "failed", what: "check", review }))).toEqual({
    word: "check-failed",
    line: "The check failed: just check",
  });
});

it("says for how long it waits, in the largest whole unit", () => {
  const now = 10 * 24 * 3600_000;
  expect(
    [0, 59_000, 12 * 60_000, 3 * 3600_000, 26 * 3600_000, 3 * 24 * 3600_000].map((ago) => waited(now - ago, now)),
  ).toEqual([
    "waiting under 1 min",
    "waiting under 1 min",
    "waiting 12 min",
    "waiting 3 h",
    "waiting 1 day",
    "waiting 3 days",
  ]);
  expect(waited(null, now)).toBe("");
});
