import { expect, it } from "vitest";
import { clipQuote, findQuoted, QUOTE_MAX, quotedAnswers, quotes, splitQuote, withQuote, withQuotes } from "./quote";

it("quotes a passage on one line, cut to its limit, and reads it back from the sent text", () => {
  expect(clipQuote("  one\n  two  ")).toBe("one two");
  const long = clipQuote("word ".repeat(100));
  expect(long.length).toBeLessThanOrEqual(QUOTE_MAX);
  expect(long.endsWith("…")).toBe(true);

  const sent = withQuote("Run it?", "yes\n\nand then stop");
  expect(sent).toBe("> Run it?\n\nyes\n\nand then stop");
  expect(splitQuote(sent)).toEqual({ quote: "Run it?", rest: "yes\n\nand then stop" });
  expect(withQuote(null, "yes")).toBe("yes");
  // A message that only starts like a quote, with nothing after it, stays as it is.
  expect(splitQuote("> just a quote")).toEqual({ quote: null, rest: "> just a quote" });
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
