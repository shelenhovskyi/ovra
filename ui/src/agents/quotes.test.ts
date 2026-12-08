import { beforeEach, describe, expect, it } from "vitest";
import { pillText, trimText } from "./inline";
import { isQuoteSized, quoteAuthor, quoteBlock, quoteLabel, quoteParts, quotes } from "./quotes.svelte";

const SLACK =
  "Tetiana Buian  [2:07 PM]\nThe Create tablet screen does not match the design. (edited)\n[2:07 PM] build 25";

describe("someone else's words in a message", () => {
  beforeEach(() => {
    localStorage.clear();
    quotes.set("t", []);
  });

  it("takes a paste of three lines or 300 characters as a quote, shorter as typing", () => {
    expect(isQuoteSized(SLACK)).toBe(true);
    expect(isQuoteSized("one\ntwo")).toBe(false);
    expect(isQuoteSized("x".repeat(300))).toBe(true);
  });

  it("reads the author from a chat app's header line, and nothing from plain words", () => {
    expect(quoteAuthor(SLACK)).toBe("Tetiana Buian");
    expect(quoteAuthor("Zoë Brontë 14:07\nlooking")).toBe("Zoë Brontë");
    expect(quoteAuthor("Tetiana Buian, [08.12.2026 14:07]\nhi")).toBe("Tetiana Buian");
    expect(quoteAuthor("Fix the build\nit fails\nat step 3")).toBeNull();
  });

  it("names the pill by who and how long, numbered when taken", () => {
    expect(quoteLabel({ from: "Tetiana Buian", text: SLACK }, [])).toBe("Tetiana Buian · 3 lines");
    expect(quoteLabel({ from: null, text: "a" }, ["Pasted text · 1 line"])).toBe("Pasted text · 1 line 2");
  });

  it("sends the pill as a quote block on lines of its own, and reads it back", () => {
    const quote = { label: "Tetiana Buian · 3 lines", from: "Tetiana Buian", text: SLACK };
    quotes.set("t", [quote]);
    const typed = `Handle this ${pillText(quote.label)} please`;
    const sent = quotes.expand("t", trimText(typed));
    expect(sent).toBe(`Handle this\n${quoteBlock(quote)}\nplease`);
    expect(sent).toContain('<quote from="Tetiana Buian">\nTetiana Buian  [2:07 PM]');
    expect(quoteParts(sent)).toEqual([
      { text: "Handle this\n" },
      { quote: { from: "Tetiana Buian", text: SLACK } },
      { text: "\nplease" },
    ]);
  });

  it("keeps a box's quotes across a restart", () => {
    quotes.set("t", [{ label: "q · 3 lines", from: null, text: "a\nb\nc" }]);
    expect(JSON.parse(localStorage.getItem("ovra.quotes") ?? "{}").t).toHaveLength(1);
  });
});
