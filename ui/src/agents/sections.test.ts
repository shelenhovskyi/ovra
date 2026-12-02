import { expect, it } from "vitest";
import { answerScaffold, readyItems, reportSections } from "./sections";

const report = `All 33 archives are new; nothing from build 20 is fixed on dev.

## Summary
Nothing was built or run.

## Needs you
### Designer
- Which prototype is the latest? (#24, #29)
- Stop or pause? (#08)

## Ready to start
#06, #07, #11

## A. Create · Play a melody
Look fixes and one spec change (#29).

- #32 Remove the rounding \`RecordAppearance.swift:12\`

## All archives
| # | Build |
|---|---|
| 00 | 20 |
| 01 | 20 |

\`\`\`
## Needs you (in code, not a section)
\`\`\``;

it("splits a report into its result and sections, each with one line", () => {
  const parsed = reportSections(report);
  expect(parsed?.intro).toBe(
    "All 33 archives are new; nothing from build 20 is fixed on dev.\n\nNothing was built or run.",
  );
  expect(parsed?.sections.map((s) => [s.title, s.line, s.needs])).toEqual([
    ["Needs you", "2 questions", true],
    ["Ready to start", "#06, #07, #11", false],
    ["A. Create · Play a melody", "Look fixes and one spec change (#29).", false],
    ["All archives", "2 rows", false],
  ]);
  expect(parsed?.sections[2]?.body).toBe("- #32 Remove the rounding `RecordAppearance.swift:12`");
  expect(parsed?.sections[3]?.body).toContain("## Needs you (in code");
});

it("leaves an answer without Needs you or Ready to start as text", () => {
  expect(reportSections("Done.\n\n## Changes\n- a\n\n## Tests\n- b")).toBeNull();
  expect(reportSections("```\n## Needs you\n```")).toBeNull();
});

it("takes a wrapped first paragraph whole as the line, and keeps C# in a title", () => {
  const parsed = reportSections(
    "Done.\n\n## Needs you\nOne question about\nthe keys.\n\n- Which? (item 8)\n\n## C# ##\n- a",
  );
  expect(parsed?.sections.map((s) => [s.title, s.line, s.body])).toEqual([
    ["Needs you", "One question about the keys.", "- Which? (item 8)"],
    ["C#", "1 item", "- a"],
  ]);
});

it("hands out the Ready to start items, numbered or bulleted, even one", () => {
  const numbered =
    "Done.\n\n## Ready to start\n1. Fix the race\n   in `watch.rs`\n2. Fix the test\n\n## B\n3. Not this";
  expect(readyItems(numbered).map((i) => [i.n, i.title])).toEqual([
    [1, "Fix the race"],
    [2, "Fix the test"],
  ]);
  expect(readyItems(numbered)[0]?.body).toBe("Fix the race\nin `watch.rs`");
  expect(readyItems("## Ready to start\n- **Bump** the lock\n  - a detail").map((i) => [i.n, i.title])).toEqual([
    [1, "Bump the lock"],
  ]);
  expect(readyItems("## Ready to start\nItems 6 and 7.")).toEqual([]);
  expect(readyItems("1. a\n2. b")).toEqual([]);
});

it("quotes each Needs you question in a reply, with room to answer under it", () => {
  expect(answerScaffold(report)).toBe("> Which prototype is the latest? (#24, #29)\n\n\n> Stop or pause? (#08)\n\n");
  expect(answerScaffold("## Needs you\nShould `main` be **kept**?\n\n## Ready to start\nNone")).toBe(
    "> Should main be kept?\n\n",
  );
  expect(answerScaffold("## Ready to start\n1. a")).toBeNull();
});
