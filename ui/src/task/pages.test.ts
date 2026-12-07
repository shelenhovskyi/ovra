import { expect, it } from "vitest";
import type { ReviewItem } from "../lib/protocol/review";
import { isPage, pointedWords, taskPages } from "./pages";

const item = (session: string, state: ReviewItem["state"], files: [string, "added" | "deleted"][], mode = "isolated") =>
  ({
    id: `r-${session}`,
    project: "p1",
    session,
    mode,
    state,
    summary: null,
    files: files.map(([path, kind]) => ({
      path,
      kind,
      from: null,
      by: "agent",
      additions: 1,
      deletions: 0,
      blocked: false,
    })),
  }) as unknown as ReviewItem;

it("lists a task's pages where they are now, an index first", () => {
  const items = [
    item("w1", "open", [
      ["site/slides.html", "added"],
      ["site/index.html", "added"],
      ["site/app.js", "added"],
      ["old.html", "deleted"],
    ]),
    item("w2", "approved", [["docs/a.htm", "added"]]),
    item("w3", "rejected", [["gone.html", "added"]]),
    item("lead", "open", [["direct.html", "added"]], "direct"),
    item("other", "open", [["theirs.html", "added"]]),
  ];
  expect(taskPages(["lead", "w1", "w2", "w3"], items)).toEqual([
    { path: "site/index.html", work_dir: "w1" },
    { path: "direct.html", work_dir: null },
    { path: "docs/a.htm", work_dir: null },
    { path: "site/slides.html", work_dir: "w1" },
  ]);
  expect([isPage("a/B.HTML"), isPage(".git/x.html"), isPage("a.html.js")]).toEqual([true, false, false]);
});

it("words an element the person pointed at for the reply box", () => {
  expect(pointedWords("a.html", { selector: "h1", text: " Big\n title " })).toBe(
    'On the page a.html, this element: `h1` (" Big title ")\n',
  );
  expect(pointedWords("a.html", { selector: 3 })).toBe("On the page a.html, this element: ``\n");
});
