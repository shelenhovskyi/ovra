import { expect, it } from "vitest";
import shared from "../../../crates/core/src/orchestration/needs_you_cases.json";
import {
  answerScaffold,
  asksAgain,
  introParts,
  leadsWithResult,
  needsItems,
  needsQuestions,
  readyItems,
  reportSections,
} from "./sections";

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

const withStatus = `Simulator started, but I cannot show its window.

The worker did not find Simulator.app on this Mac.

## Status
- done: Equip CR manual started
- failed: Simulator.app not found
- Waiting: manual-run waits for you

## Needs you
- Sign in on the simulator?`;

it("reads ## Status lines as chips and leaves them out of the sections", () => {
  const parsed = reportSections(withStatus);
  expect(parsed?.status).toEqual([
    { kind: "done", text: "Equip CR manual started" },
    { kind: "failed", text: "Simulator.app not found" },
    { kind: "waiting", text: "manual-run waits for you" },
  ]);
  expect(parsed?.sections.map((s) => s.title)).toEqual(["Needs you"]);
  expect(introParts(parsed?.intro ?? "")).toEqual({
    first: "Simulator started, but I cannot show its window.",
    rest: "The worker did not find Simulator.app on this Mac.",
  });
});

it("makes a report of a Status section alone, any line a chip, and keeps a table as a section", () => {
  expect(reportSections("Done.\n\n## Status\n- done: tests pass")?.status).toHaveLength(1);
  const plain = reportSections(
    "Done.\n\n## Status\n- working: sim-tools-check runs\nAll good, mostly.\n\n## Needs you\n- Ship?",
  );
  expect(plain?.status).toEqual([
    { kind: "note", text: "working: sim-tools-check runs" },
    { kind: "note", text: "All good, mostly." },
  ]);
  expect(plain?.sections.map((s) => s.title)).toEqual(["Needs you"]);
  const table = reportSections("Done.\n\n## Status\n| a | b |\n|---|---|\n| 1 | 2 |");
  expect(table?.status).toEqual([]);
  expect(table?.sections.map((s) => s.title)).toEqual(["Status"]);
});

it("reads Needs you items as cards: first sentence as the title, the rest as details", () => {
  const items = needsItems(
    "Two things wait.\n\n### You\n- Open the device as you usually do. In Xcode 27 that is Window, Devices.\n  - sign in there\n- Then say `Signed in`?\n",
  );
  expect(items.map((i) => [i.n, i.title, i.details])).toEqual([
    [1, "Open the device as you usually do.", "In Xcode 27 that is Window, Devices.\n\n- sign in there"],
    [2, "Then say Signed in?", ""],
  ]);
  expect(items[0]?.text).toBe(
    "Open the device as you usually do. In Xcode 27 that is Window, Devices. - sign in there",
  );
  expect(needsItems("Which prototype is the latest?")).toEqual([]);
  // A lead-in with a colon is never a card's whole title: an empty-looking "Still waiting:" card.
  expect(needsItems("- Still waiting: you to switch the task to Work alone.").map((i) => [i.title, i.details])).toEqual(
    [["Still waiting: you to switch the task to Work alone.", ""]],
  );
  expect(needsItems("- Still waiting:\n  - your sign-in").map((i) => [i.title, i.details])).toEqual([
    ["Still waiting: - your sign-in", ""],
  ]);
});

it("reads prose that asks nothing as one step, and never puts the Still waiting line in a question", () => {
  // Owner, 2026-12-10: a reminder came as a question with no way to answer it, "Still waiting: 1 earlier." in it.
  const body = "Still waiting: 1 earlier.\nThe change is only in a temporary folder and may be lost.";
  expect(needsItems(body).map((i) => [i.title, i.todo, i.text])).toEqual([
    [
      "The change is only in a temporary folder and may be lost.",
      true,
      "The change is only in a temporary folder and may be lost.",
    ],
  ]);
  expect(needsItems("Still waiting: 2 earlier.")).toEqual([]);
  expect(needsItems("今すぐ出す？")).toEqual([]);
  expect(needsQuestions(`Done.\n\n## Needs you\nStill waiting: 1 earlier.\nShip it now?`)).toEqual(["Ship it now?"]);
});

it("reads a decision marked (pick any) as one that takes several of its options", () => {
  const [item, plainList] = needsItems(
    "- Which sign-ins? (pick any)\n  - Apple\n  - Google\n- Which name? (pick any)\n",
  );
  expect([item?.title, item?.several, item?.options.map((o) => o.label)]).toEqual([
    "Which sign-ins?",
    true,
    ["Apple", "Google"],
  ]);
  // An option holding "; " could not be told apart in the answer: one pick then.
  expect(needsItems("- Which? (pick any)\n  - A; B (recommended)\n  - C\n")[0]?.several).toBe(false);
  // No options under it: an open question, the mark taken off.
  expect([plainList?.title, plainList?.several]).toEqual(["Which name?", false]);
});

it("reads a step for the person and a decision's options from a Needs you list", () => {
  const items = needsItems(
    "- todo: Update #63890 in Redmine. Both are in development.\n- What to do with #63484?\n  - Close it after a device check (recommended)\n  - Leave it open\n- Which name?\n  - One\n  - Two\n",
  );
  expect(items.map((i) => [i.title, i.todo, i.options])).toEqual([
    ["Update #63890 in Redmine.", true, []],
    [
      "What to do with #63484?",
      false,
      [
        { label: "Close it after a device check", recommended: true },
        { label: "Leave it open", recommended: false },
      ],
    ],
    // A question's sub-items are its options with no recommendation too (owner, 2026-12-11).
    [
      "Which name?",
      false,
      [
        { label: "One", recommended: false },
        { label: "Two", recommended: false },
      ],
    ],
  ]);
  expect(items[1]?.details).toBe("");
  expect(items[2]?.details).toBe("");
  expect(items[0]?.text).toBe("Update #63890 in Redmine. Both are in development.");
});

it("leaves out a Needs you item in any language that an open ask already asks", () => {
  const report = reportSections(
    // Greek stands in for any non-Latin language (the repository holds no Cyrillic).
    "Έτοιμο.\n\n## Needs you\n- Σχέδια και περιγραφές εργασιών #63899–#63906: θα τα δώσετε;\n- Push develop?",
    ["Σχέδια και περιγραφές εργασιών #63899–#63906"],
  );
  expect(report?.sections.find((s) => s.needs)?.text).toBe("- Push develop?");
});

it("drops a Needs you that says nothing waits, its notes joining the result", () => {
  const report = reportSections(
    "Checked all three flows.\n\n## Needs you\n\nNothing needs a decision. Two things to be aware of:\n\n- the phone sleeps\n- logs are long\n\n## Status\n\n- done: three flows",
  );
  expect(report?.sections).toEqual([]);
  expect(report?.intro).toBe(
    "Checked all three flows.\n\nNothing needs a decision. Two things to be aware of:\n\n- the phone sleeps\n- logs are long",
  );
});

it("leaves out a Needs you item that an Ovra card already asks, and keeps the others", () => {
  const text =
    "The branch is dev.\n\n## Needs you\n\n1. Approve adding example.com to the network list.\n2. Pick a name for the release branch.";
  const card = "Network: allow You asked me to open https://example.com and the browser can't reach it. example.com";
  const report = reportSections(text, [card]);
  expect(report?.sections.map((s) => s.text)).toEqual(["2. Pick a name for the release branch."]);
  // Every item asked on a card: no Needs you at all, only the result.
  const one = "The branch is dev.\n\n## Needs you\n\n1. Approve adding example.com to the network list.";
  expect(reportSections(one, [card])?.sections).toEqual([]);
  // A site the browser waits to open counts too; an unrelated ask does not.
  expect(reportSections(one, ["https://example.com"])?.sections).toEqual([]);
  expect(reportSections(one, ["Which test runner should the project use?"])?.sections).toHaveLength(1);
  expect(reportSections(one)?.sections).toHaveLength(1);
});

it("keeps a Needs you item that names a card's host but asks something else", () => {
  const text = "Done.\n\n## Needs you\n\n1. Review the release notes before I publish them to the team.";
  // An answered site card leaves only its host: an item about that host alone is that card again.
  expect(reportSections(text, ["example.com"])?.sections).toHaveLength(1);
  const site = "Done.\n\n## Needs you\n\n1. Allow example.com for the browser.";
  expect(reportSections(site, ["example.com"])?.sections).toEqual([]);
  // A full origin shares no words through its scheme.
  const other = "Done.\n\n## Needs you\n\n1. Pick the https certificate the server should use.";
  expect(reportSections(other, ["https://example.com"])?.sections).toHaveLength(1);
});

it("an answer leads with its result only when more follows it", () => {
  // Plain text of three blocks, and a result with a Needs you report: the same either way it is drawn.
  expect(leadsWithResult("Found it.\n\nWhy.\n\n- a\n- b")).toBe(true);
  expect(leadsWithResult("Found it.\n\n## Needs you\n- Pick one.")).toBe(true);
  expect(leadsWithResult("3 tests fail on main.\n\nWhy.\n\nMore.")).toBe(true);
  expect(leadsWithResult("```\nx\n```\n\nWhy.\n\nMore.")).toBe(false);
  // One paragraph, or one more block, stays as it is.
  expect(leadsWithResult("Done.")).toBe(false);
  expect(leadsWithResult("Here is the fix:\n\n```rust\nfn a() {}\n\nfn b() {}\n```")).toBe(false);
  // An answer that opens with a heading or a list has no result line to lift.
  expect(leadsWithResult("## Plan\n\nOne.\n\nTwo.")).toBe(false);
  expect(leadsWithResult("- one\n\n- two\n\n- three")).toBe(false);
});

it("knows an answer that asks again under Needs you, a count of what waits included", () => {
  expect(asksAgain("Here.\n\n## Needs you\nStill waiting: 3 earlier.")).toBe(true);
  expect(asksAgain("Built.\n\n## Needs you\n- Ship it?")).toBe(true);
  expect(asksAgain("Three questions wait for you.")).toBe(false);
  expect(asksAgain("Done.\n\n## Needs you\nNothing needs a decision.")).toBe(false);
});

it("reads Needs you as the cases it shares with the core say", () => {
  // The core's board questions and these cards read one list the same way (core board.rs `needs_items`).
  for (const { report, items } of shared.cases) {
    const body = reportSections(report)?.sections.find((s) => s.needs)?.text ?? "";
    const got = needsItems(body).map((i) => ({
      options: i.options.map((o) => o.label),
      recommended: i.options.some((o) => o.recommended) ? i.options.findIndex((o) => o.recommended) : null,
      several: i.several,
      todo: i.todo,
    }));
    expect(got, report).toEqual(items);
  }
});
