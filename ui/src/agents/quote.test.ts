import { expect, it } from "vitest";
import {
  clipQuote,
  FULLER_MAX,
  findQuoted,
  fullerQuote,
  outOfContext,
  QUOTE_MAX,
  quotedAnswers,
  quotes,
  splitQuote,
  withQuote,
  withQuotes,
} from "./quote";

it("quotes a passage on one line, cut to its limit, and reads it back from the sent text", () => {
  expect(clipQuote("  one\n  two  ")).toBe("one two");
  const long = clipQuote("word ".repeat(100));
  expect(long.length).toBeLessThanOrEqual(QUOTE_MAX);
  expect(long.endsWith("…")).toBe(true);

  const sent = withQuote("Run it?", "yes\n\nand then stop");
  expect(sent).toBe("> Run it?\n\nyes\n\nand then stop");
  expect(splitQuote(sent)).toEqual({ quote: "Run it?", full: "Run it?", rest: "yes\n\nand then stop" });
  expect(withQuote(null, "yes")).toBe("yes");
  // A message that only starts like a quote, with nothing after it, stays as it is.
  expect(splitQuote("> just a quote")).toEqual({ quote: null, full: null, rest: "> just a quote" });
});

it("finds the smallest block that holds the quote, the latest before the reply", () => {
  document.body.innerHTML = `
    <div data-testid="agent-text" id="first"><ul><li id="old">Run the suite?</li></ul></div>
    <div data-testid="agent-text"><p>Done.</p><ul><li id="a">Run the   suite?<button data-find-skip>Reply</button></li><li>Add the string</li></ul></div>
    <p id="reply">reply</p>
    <div data-testid="agent-text"><ul><li id="later">Run the suite?</li></ul></div>`;
  const reply = document.getElementById("reply") as HTMLElement;
  expect(findQuoted(document.body, "Run the suite?", reply)?.id).toBe("a");
  // Cut with an ellipsis: its start still finds it.
  expect(findQuoted(document.body, "Run the su…", reply)?.id).toBe("a");
  expect(findQuoted(document.body, "Nothing like it", reply)).toBeNull();
});

it("reads every quoted passage of a message with its answer, and writes them back", () => {
  const text = withQuotes([
    { quote: "Sign in?", answer: "Done" },
    { quote: "Full flow?", answer: "Yes\n\nall of it" },
  ]);
  expect(text).toBe("> Sign in?\n\nDone\n\n> Full flow?\n\nYes\n\nall of it");
  expect(quotedAnswers(text)).toEqual([
    { quote: "Sign in?", answer: "Done" },
    { quote: "Full flow?", answer: "Yes\n\nall of it" },
  ]);
  expect(quotedAnswers("no quote here")).toEqual([]);
  expect(quotes("Sign in on the…", "Sign in on the simulator.")).toBe(true);
  expect(quotes("Other", "Sign in")).toBe(false);
});

it("quotes a passage the agent may no longer have in full, line by line, while the bubble shows one line", () => {
  const passage = `Plan:\n\n\n- move the store  \n- add the test\n\n${"word ".repeat(30)}`;
  const sent = withQuote(passage, "the second one", passage);
  expect(sent).toBe(
    `> Plan:\n>\n> - move the store\n> - add the test\n>\n> ${"word ".repeat(30).trim()}\n\nthe second one`,
  );
  const split = splitQuote(sent);
  expect(split.rest).toBe("the second one");
  expect(split.full).toBe(fullerQuote(passage));
  expect(split.quote).toBe(clipQuote(passage));
  expect(split.quote?.length).toBeLessThanOrEqual(QUOTE_MAX);
  // A Needs you card answered with a fuller quote still reads as one pair.
  expect(quotedAnswers(sent)).toEqual([{ quote: fullerQuote(passage), answer: "the second one" }]);

  const long = fullerQuote("word ".repeat(1000));
  expect(long.length).toBeLessThanOrEqual(FULLER_MAX);
  expect(long.endsWith("…")).toBe(true);
});

it("tells a passage above a compacted or new-conversation line from one below it", () => {
  document.body.innerHTML = `
    <div data-testid="agent-text"><p>Old plan: move the store</p></div>
    <span data-forgets>Context compacted</span>
    <div data-testid="agent-text"><p>New plan: keep the store</p></div>`;
  expect(outOfContext(document.body, "Old plan: move the store")).toBe(true);
  expect(outOfContext(document.body, "New plan: keep the store")).toBe(false);
  // Not found: the short quote is enough.
  expect(outOfContext(document.body, "Nothing like it")).toBe(false);
});
