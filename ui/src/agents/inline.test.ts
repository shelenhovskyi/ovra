import { describe, expect, it } from "vitest";
import {
  freeLabel,
  insertToken,
  MARK,
  notedItems,
  noteOf,
  partsOf,
  pillText,
  removeToken,
  shortLabel,
  tokenAt,
  tokensIn,
  trimText,
} from "./inline";

describe("pills in the message's text", () => {
  it("names a macOS or Windows screenshot by its time, other files as they are", () => {
    expect(shortLabel("Screenshot 2026-12-04 at 10.33.36.png")).toBe("Screenshot 10.33");
    expect(shortLabel("Screen Shot 2026-12-04 at 9.05.01 PM.png")).toBe("Screen Shot 9.05");
    expect(shortLabel("Screenshot 2026-12-04 at 10.33.36 copy.png")).toBe("Screenshot 10.33");
    // The attachments folder numbers a second copy of one name.
    expect(shortLabel("Screenshot 2026-12-04 at 10.33.36-2.png")).toBe("Screenshot 10.33");
    expect(shortLabel("pasted.png")).toBe("pasted.png");
    expect(shortLabel("Screenshot notes.md")).toBe("Screenshot notes.md");
  });

  it("keeps a first pill's mark when the text is trimmed for sending", () => {
    const text = `${MARK}notes.txt  ${MARK}shot.png look at these \n`;
    expect(trimText(` \n${text}`)).toBe(`${MARK}notes.txt  ${MARK}shot.png look at these`);
    expect(tokensIn(trimText(text), ["notes.txt", "shot.png"]).map((t) => t.label)).toEqual(["notes.txt", "shot.png"]);
  });

  it("numbers a name another pill has", () => {
    expect(freeLabel("a.png", [])).toBe("a.png");
    expect(freeLabel("a.png", ["a.png", "a.png 2"])).toBe("a.png 3");
  });

  it("puts a pill at the caret with a space on either side, and finds it again", () => {
    const put = insertToken("look atand fix", 7, "Screenshot 10.33");
    expect(put.text).toBe(`look at ${MARK}\u2060Screenshot\u00a010.33 and fix`);
    expect(put.caret).toBe(`look at ${pillText("Screenshot 10.33")} `.length);
    expect(tokensIn(put.text, ["Screenshot 10.33"])).toEqual([
      { start: 8, end: 8 + pillText("Screenshot 10.33").length, label: "Screenshot 10.33" },
    ]);
    // Sent without the joiner, and as older text has it, with plain spaces.
    expect(tokensIn(trimText(put.text), ["Screenshot 10.33"]).map((t) => t.label)).toEqual(["Screenshot 10.33"]);
    expect(trimText(put.text)).toBe(`look at ${MARK}Screenshot\u00a010.33 and fix`);
    // The same words typed by hand are no pill.
    expect(tokensIn("look at Screenshot 10.33", ["Screenshot 10.33"])).toEqual([]);
  });

  it("keeps two spaces between pills side by side, so they stand apart", () => {
    const one = insertToken("", 0, "a.png");
    const two = insertToken(one.text, one.caret, "b.png", tokensIn(one.text, ["a.png"]));
    expect(two.text).toBe(`${pillText("a.png")}  ${pillText("b.png")} `);
    expect(two.caret).toBe(two.text.length);
    // Put before a pill, it leaves two spaces after it.
    expect(insertToken(two.text, 0, "c.png").text).toBe(
      `${pillText("c.png")}  ${pillText("a.png")}  ${pillText("b.png")} `,
    );
  });

  it("takes the longer of two names that start alike", () => {
    const text = `${MARK}a.png 2 and ${MARK}a.png`;
    expect(tokensIn(text, ["a.png", "a.png 2"]).map((t) => t.label)).toEqual(["a.png 2", "a.png"]);
  });

  it("takes a pill out whole on Backspace after it or Delete before it, closing the space", () => {
    const text = `see ${MARK}b.rs now`;
    const [token] = tokensIn(text, ["b.rs"]);
    if (!token) throw new Error("no pill");
    expect(tokenAt([token], token.end, false)).toBe(token);
    expect(tokenAt([token], token.start, false)).toBeUndefined();
    expect(tokenAt([token], token.start, true)).toBe(token);
    expect(removeToken(text, token)).toEqual({ text: "see now", caret: 4 });
  });

  it("splits the text into words and pills for drawing", () => {
    expect(partsOf(`a ${MARK}x.png b`, ["x.png"])).toEqual([
      { text: "a " },
      { token: { start: 2, end: 8, label: "x.png" } },
      { text: " b" },
    ]);
  });

  it("reads the items a context note names", () => {
    const note =
      "Image: `.ovra-attachments/Screenshot.png`, attached to this message\n\nFile: `README.md`\n\nFolder: `src/`";
    expect(notedItems(note)).toEqual([
      { path: ".ovra-attachments/Screenshot.png", image: true },
      { path: "README.md", image: false },
      { path: "src/", image: false },
    ]);
  });

  it("names a sent message's files from its context as the core's note does", () => {
    const note = noteOf([
      { kind: "image", path: ".ovra-attachments/a.png" },
      { kind: "folder", path: "src" },
      { kind: "terminal", title: "zsh", text: "ls" },
    ]);
    expect(notedItems(note ?? "")).toEqual([
      { path: ".ovra-attachments/a.png", image: true },
      { path: "src/", image: false },
    ]);
    expect(noteOf([])).toBeUndefined();
  });
});

it("tells pills by their marks alone where the items are not known", async () => {
  const { guessTokens } = await import("./inline");
  const text = `see ${MARK}Screenshot 10.33 2 and ${MARK}attach.ts now`;
  expect(guessTokens(text).map((t) => t.label)).toEqual(["Screenshot 10.33 2", "attach.ts"]);
});

it("guesses whole names with no-break spaces, as the box now sends them", async () => {
  const { guessTokens } = await import("./inline");
  const text = trimText(`take ${pillText("testflight_feedback (13).zip")}  ${pillText("Screenshot 10.33")} too`);
  expect(guessTokens(text).map((t) => t.label)).toEqual(["testflight_feedback (13).zip", "Screenshot 10.33"]);
  expect(partsOf(text, guessTokens(text)).map((p) => ("text" in p ? p.text : "pill"))).toEqual([
    "take ",
    "pill",
    "  ",
    "pill",
    " too",
  ]);
});
