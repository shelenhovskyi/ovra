import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { readAnswer } from "./agent-prompt";
import { CARD_TINT, checkTheme, fixTheme } from "./checks";
import { parse, tint, toHex } from "./colour";
import { readTheme, themeFileName, writeTheme } from "./file";
import { BUILT_IN, PAPER, resolve, type Theme, themeCss } from "./themes";

const paper = BUILT_IN[0] as Theme;

describe("built-in themes", () => {
  it.each(BUILT_IN.map((t) => [t.name, t] as const))("%s passes every readability check", (_, theme) => {
    expect(checkTheme(theme).map((p) => `${p.scheme}: ${p.what} ${p.how}`)).toEqual([]);
  });

  it("draws Paper with theme.css alone", () => {
    expect(themeCss(paper)).toBe("");
    expect(resolve(paper, "light")).toEqual(PAPER.light);
  });
});

describe("project cards", () => {
  it("checks the same tint the task list draws", () => {
    const block = readFileSync(`${import.meta.dirname}/../list/ProjectBlock.svelte`, "utf8");
    expect(block).toContain(`oklch(from var(--s2) l ${CARD_TINT} var(--hue))`);
  });

  it("tints at the colour's own lightness: no chroma leaves a grey as it is", () => {
    expect(toHex(tint(parse("#808080"), 0, 120))).toBe("#808080");
    expect(toHex(tint(parse("#201f1d"), CARD_TINT, 330))).not.toBe("#201f1d");
  });
});

describe("a theme of one's own", () => {
  const orange: Theme = { id: "own-1", name: "Orange", dark: { accent: "#ff9900" }, light: {} };

  it("derives the tints and the ink of a changed accent, and keeps the rest of Paper", () => {
    const c = resolve(orange, "dark");
    expect(c["accent-soft"]).toBe("rgba(255, 153, 0, 0.14)");
    expect(c["accent-ink"]).toBe("#000000");
    expect(c.s1).toBe(PAPER.dark.s1);
    expect(c.separator).toBe(PAPER.dark.separator);
  });

  it("outranks theme.css only in the scheme it changes, and leaves a remote window its own accent", () => {
    const css = themeCss({ ...orange, radius: 4, textSize: 110 });
    expect(css).toContain(':root[data-theme][data-scheme="dark"] {\n  --accent: #ff9900;');
    expect(css).not.toContain('data-scheme="light"');
    expect(css).toContain("--r-control: 4px;");
    expect(css).toContain("font-size: 110%;");
    const more = css.slice(css.indexOf("@media (prefers-contrast: more)"));
    for (const ring of ["--island-ring:", "--card-shadow:", "--shadow:", "--text-2:"]) expect(more).toContain(ring);
    expect(themeCss(orange, { remote: true })).not.toContain("--accent:");
  });

  it("finds what is hard to read and fixes it by moving only those colours", () => {
    const pale: Theme = { id: "own-2", name: "Pale", dark: {}, light: { "text-2": "#bbbbbb", accent: "#ffcc00" } };
    const problems = checkTheme(pale);
    expect(problems.map((p) => p.token)).toContain("text-2");
    expect(problems.every((p) => p.scheme === "light")).toBe(true);
    const fixed = fixTheme(pale);
    expect(checkTheme(fixed).map((p) => `${p.what} ${p.how}`)).toEqual([]);
    expect(fixed.light.text).toBeUndefined();
    expect(fixed.dark).toEqual({});
  });
});

describe("fonts", () => {
  it("quotes each family itself and drops names with other characters", () => {
    expect(themeCss({ id: "own-f", name: "F", dark: {}, light: {}, font: "Inter, Noto Sans" })).toContain(
      '--font: "Inter", "Noto Sans", system-ui, sans-serif;',
    );
    for (const font of ['Inter"', "In\nter", "a{b}"])
      expect(themeCss({ id: "own-f", name: "F", dark: {}, light: {}, font })).not.toContain("--font");
    // A word that names an object's own property is just a font name.
    expect(themeCss({ id: "own-f", name: "F", dark: {}, light: {}, font: "constructor" })).toContain('"constructor"');
  });
});

describe("theme files", () => {
  it("round-trips a theme", () => {
    const theme: Theme = {
      id: "own-3",
      name: "Sea",
      base: "graphite",
      dark: { accent: "#55aaff" },
      light: { s1: "#fafcff" },
      radius: 12,
      density: "roomy",
      font: "serif",
      codeFont: "JetBrains Mono",
      textSize: 110,
    };
    const read = readTheme(writeTheme(theme));
    expect(read).toEqual({ ok: true, theme: { ...theme, id: "" } });
    expect(themeFileName(theme)).toBe("sea.ovra-theme.json");
  });

  it("keeps only known colour tokens with colour values, so a file cannot carry CSS", () => {
    const read = readTheme(
      JSON.stringify({
        name: "Odd",
        dark: { accent: "#123456", text: "red; } body { display: none", script: "#000000", "--s1": "#111111" },
        font: "x; } * { color: red",
        code_font: 'Inter"',
        light: { s1: "rgb(0x10, 1e3, -5)", s2: "rgb(,,)", s3: "rgba(1, 2, 3, 0.5)" },
        radius: 900,
      }),
    );
    expect(read.ok && read.theme).toEqual({
      id: "",
      name: "Odd",
      dark: { accent: "#123456", s1: "#111111" },
      light: { s3: "rgba(1, 2, 3, 0.5)" },
      radius: 20,
    });
  });

  it("says why a file is not a theme", () => {
    expect(readTheme("nope")).toEqual({ ok: false, why: "The file is not a theme: it is not JSON." });
    expect(readTheme("{}")).toEqual({ ok: false, why: "The file has no colours or shapes of a theme." });
  });
});

describe("the agent's answer", () => {
  it("reads the last JSON block as the theme and keeps the words around it", () => {
    const answer =
      'Draft:\n```json\n{"dark":{}}\n```\nFinal:\n```json\n{"name":"Moss","dark":{"accent":"#88cc88"}}\n```\nA calm green.';
    const read = readAnswer(answer);
    expect(read.theme?.name).toBe("Moss");
    expect(read.words).toBe("Draft:\n\nFinal:\n\nA calm green.");
  });

  it("says when there is no theme", () => {
    expect(readAnswer("I cannot see the image.")).toEqual({
      theme: null,
      words: "I cannot see the image.",
      why: "The agent's answer held no theme.",
    });
  });
});
