// Contrast of the theme tokens that carry text (WCAG 2 ratios), so a colour
// change cannot quietly drop below the spec's 4.5:1 (docs/specs/quiet-style.md).
import { readdirSync, readFileSync } from "node:fs";
import { beforeEach, describe, expect, it } from "vitest";
import { CVD, deltaE, lightness, over, parse, type Rgba, ratio, simulate } from "../look/colour";
import { PAPER } from "../look/themes";

// Read from disk: Vitest does not load CSS, not even with `?raw`.
const css = readFileSync(`${import.meta.dirname}/theme.css`, "utf8");

function tokens(block: string): Record<string, string> {
  return Object.fromEntries([...block.matchAll(/--([\w-]+):\s*([^;]+);/g)].map((m) => [m[1], m[2]?.trim()]));
}

const lightAt = css.indexOf(':root[data-scheme="light"] {');
const dark = tokens(css.slice(0, lightAt));
const light = { ...dark, ...tokens(css.slice(lightAt, css.indexOf("\n}", lightAt))) };
/** The tokens a media block sets, after `start`. */
const block = (start: string) => tokens(css.slice(css.indexOf(start), css.indexOf("}\n}", css.indexOf(start))));
const contrastDark = { ...dark, ...block("@media (prefers-contrast: more) {") };
const contrastLight = { ...light, ...block('@media (prefers-contrast: more) {\n  :root[data-scheme="light"]') };

const SURFACES = ["s0", "s1", "s2", "s3", "s4"];
const TEXT = ["text", "text-2", "accent", "warn", "ok", "danger"];

// Surface steps: light needs wider ones than dark to read as separate areas.
describe.each([
  ["dark", dark, 1.04, contrastDark],
  ["light", light, 1.08, contrastLight],
] as const)("%s theme", (_, theme, step, more) => {
  /** A token's colour; an alias (`var(--warn)`) is followed to its value. */
  const c = (name: string): Rgba => {
    const alias = theme[name]?.match(/^var\(--([\w-]+)\)$/)?.[1];
    return alias ? c(alias) : parse(theme[name]);
  };
  const low: string[] = [];
  beforeEach(() => {
    low.length = 0;
  });
  const check = (what: string, value: number, min: number) => {
    if (value < min) low.push(`${what} ${value.toFixed(2)} < ${min}`);
  };

  it("keeps text, status colours and comments at 4.5:1", () => {
    for (const text of TEXT) for (const s of SURFACES) check(`${text} on ${s}`, ratio(c(text), c(s)), 4.5);
    // The top bar lies on s0: a pressed toggle there (Code, Settings) is accent on accent-soft.
    for (const tone of ["accent", "warn", "ok", "danger"])
      for (const s of ["s0", "s1", "s2"])
        check(`${tone} on ${tone}-soft/${s}`, ratio(c(tone), over(c(`${tone}-soft`), c(s))), 4.5);
    check("accent-ink on accent", ratio(c("accent-ink"), c("accent")), 4.5);
    for (const s of ["s1", "s2"]) check(`com on ${s}`, ratio(c("com"), c(s)), 4.5);
    for (const s of ["s0", "s1", "s2"]) check(`text-3 on ${s}`, ratio(c("text-3"), c(s)), 3);
    expect(low).toEqual([]);
  });

  it("keeps button text and the waiting colour at 4.5:1, and shows a button on a panel", () => {
    for (const s of SURFACES) check(`waits on ${s}`, ratio(c("waits"), c(s)), 4.5);
    for (const fill of ["btn", "btn-h"]) check(`text on ${fill}`, ratio(c("text"), c(fill)), 4.5);
    for (const text of ["text-2", "waits"]) check(`${text} on btn`, ratio(c(text), c("btn")), 4.5);
    // A fill with no edge of its own must differ from the panel under it and from its hover.
    for (const s of ["s1", "s2"]) check(`btn to ${s}`, ratio(c("btn"), c(s)), step * step);
    check("btn to btn-h", ratio(c("btn"), c("btn-h")), step);
    expect(low).toEqual([]);
  });

  it("draws a control's own edge at 3:1 on every surface, in increased contrast too", () => {
    for (const [mode, t] of [
      ["", theme],
      ["more ", more],
    ] as const) {
      const edge = parse(t["ctl-edge"]);
      for (const s of [...SURFACES, "sel"]) {
        const under = parse(t[s]);
        check(`${mode}ctl-edge on ${s}`, ratio(over(edge, under), under), 3);
      }
    }
    expect(low).toEqual([]);
  });

  it("keeps text readable on selections and menus", () => {
    for (const text of ["text", "text-2"]) {
      check(`${text} on sel`, ratio(c(text), c("sel")), 4.5);
      for (const s of ["s0", "s1", "s2"]) {
        check(`${text} on sel-focus/${s}`, ratio(c(text), over(c("sel-focus"), c(s))), 4.5);
        check(`${text} on menu/${s}`, ratio(c(text), over(c("menu"), c(s))), 4.5);
      }
    }
    for (const s of ["s1", "s2"])
      check(`text on selection/${s}`, ratio(c("text"), over(c("selection-text"), c(s))), 4.5);
    expect(low).toEqual([]);
  });

  it("raises secondary text in increased contrast", () => {
    for (const text of ["text-2", "text-3"])
      for (const s of SURFACES) check(`${text} on ${s}`, ratio(parse(more[text]), c(s)), text === "text-2" ? 7 : 4.5);
    expect(low).toEqual([]);
  });

  it("draws hairlines at 3:1 in increased contrast, where they are the panels' only edge", () => {
    for (const s of ["s0", "s1", "s2"]) check(`separator on ${s}`, ratio(over(parse(more.separator), c(s)), c(s)), 3);
    expect(low).toEqual([]);
  });

  it("tells the rail, panels and editor apart by tone, or the light sheets by their edge", () => {
    check("s0 to s1", ratio(c("s0"), c("s1")), step);
    // Light theme (Paper): the islands and the editor are both white sheets; the ring is their edge.
    if (theme === dark) check("s1 to s2", ratio(c("s1"), c("s2")), step);
    else expect(theme["island-ring"]).toMatch(/0 0 0 1px rgba/);
    expect(low).toEqual([]);
  });

  it("keeps the state colours apart for colour-blind eyes and in lightness", () => {
    const states = ["accent", "warn", "ok", "danger"];
    // Darker colours on the light theme leave less room: 10 there, 18 in the dark.
    const min = theme === dark ? 18 : 10;
    for (const [kind, m] of Object.entries(CVD))
      for (let i = 0; i < states.length; i++)
        for (let j = i + 1; j < states.length; j++) {
          const [a, b] = [states[i], states[j]].map((n) => simulate(c(n as string), m));
          check(`${kind} ${states[i]} to ${states[j]}`, deltaE(a as Rgba, b as Rgba), min);
        }
    // The waiting dot and the ready dot differ in lightness, so they part in greyscale too.
    check("waits-fill to accent in L*", Math.abs(lightness(c("waits-fill")) - lightness(c("accent"))), 8);
    // Waiting and error part in lightness in the dark, where tritan eyes see both as pink.
    if (theme === dark) check("warn to danger in L*", Math.abs(lightness(c("warn")) - lightness(c("danger"))), 15);
    expect(low).toEqual([]);
  });
});

describe("a remote machine's accent", () => {
  const remoteAt = css.indexOf(":root[data-remote] {");
  const remoteDark = { ...dark, ...tokens(css.slice(remoteAt, css.indexOf("}", remoteAt))) };
  const lightRemoteAt = css.indexOf(':root[data-remote][data-scheme="light"] {');
  const remoteLight = { ...light, ...tokens(css.slice(lightRemoteAt, css.indexOf("}", lightRemoteAt))) };

  it.each([
    ["dark", remoteDark, dark],
    ["light", remoteLight, light],
  ] as const)("keeps 4.5:1 in the %s theme and differs from the laptop's", (_, theme, own) => {
    const c = (name: string) => parse(theme[name]);
    const low: string[] = [];
    const check = (what: string, value: number) => value < 4.5 && low.push(`${what} ${value.toFixed(2)}`);
    for (const s of SURFACES) check(`accent on ${s}`, ratio(c("accent"), c(s)));
    for (const s of ["s0", "s1", "s2"])
      check(`accent on accent-soft/${s}`, ratio(c("accent"), over(c("accent-soft"), c(s))));
    check("accent-ink on accent", ratio(c("accent-ink"), c("accent")));
    expect(low).toEqual([]);
    expect(theme.accent).not.toBe(own.accent);
  });
});

describe("before the look is drawn", () => {
  it("takes the light tokens from the system, the same as data-scheme light", () => {
    const at = css.indexOf("  :root:not([data-scheme]) {");
    expect(tokens(css.slice(at, css.indexOf("\n  }", at)))).toEqual(
      tokens(css.slice(lightAt, css.indexOf("\n}", lightAt))),
    );
  });
});

describe("Paper in look/themes.ts", () => {
  it.each([
    ["dark", dark],
    ["light", light],
  ] as const)("has the %s colours of theme.css", (scheme, css) => {
    const resolved = (name: string): string => css[name]?.match(/^var\(--([\w-]+)\)$/)?.[1] ?? name;
    const fromCss = Object.fromEntries(Object.keys(PAPER[scheme]).map((k) => [k, css[resolved(resolved(k))]]));
    expect(PAPER[scheme]).toEqual(fromCss);
  });
});

describe("buttons", () => {
  it("gives a button no panel styles the theme's look, not the browser's bevel", () => {
    const rule = css.match(/:where\(button\) \{([^}]*)\}/)?.[1] ?? "";
    expect(rule).toContain("border: 1px solid transparent");
    expect(rule).toContain("background-color: var(--s3)");
  });
});

// The new board's areas (plan 6.4): --text-3 is for decoration, never for words.
describe("the board's areas", () => {
  it("never colour text with --text-3", () => {
    const src = `${import.meta.dirname}/..`;
    const found = ["home", "sheet", "needs", "task", "review", "code", "start"].flatMap((area) =>
      readdirSync(`${src}/${area}`)
        .filter((file) => file.endsWith(".svelte"))
        .filter((file) => /(^|[\s;{])color:\s*var\(--text-3\)/m.test(readFileSync(`${src}/${area}/${file}`, "utf8")))
        .map((file) => `${area}/${file}`),
    );
    expect(found).toEqual([]);
  });
});

describe("type", () => {
  it("leaves the root at the person's own size, so rem tokens mean 16 px steps", () => {
    // A rem font on html makes every other rem relative to it (15 px, not 16).
    const html = css.match(/\nhtml \{([^}]*)\}/)?.[1] ?? "";
    expect(html).toMatch(/font-size:\s*100%/);
    expect(css.match(/\nhtml,\nbody \{([^}]*)\}/)?.[1] ?? "").not.toMatch(/font:/);
  });
});

describe("fields", () => {
  it("edge every field at --ctl-edge unless it sits bare inside a framed box", () => {
    const at = css.indexOf("textarea:not(:where(.bare, .bare *))");
    expect(at).toBeGreaterThan(0);
    expect(css.slice(at, css.indexOf("}", at))).toMatch(/box-shadow: inset 0 0 0 1px var\(--ctl-edge\)/);
  });
});
