// Readability checks for a theme, the rules theme.test.ts holds Paper to:
// text at 4.5:1 on every surface it sits on, icons at 3:1, and the state
// colours apart for colour-blind eyes. `fixTheme` moves the colours that
// fail just far enough, lighter on dark surfaces and darker on light ones.

import { HUES } from "../shell/open-projects.svelte";
import { CVD, deltaE, lightness, nudge, over, parse, type Rgba, ratio, simulate, tint, toHex } from "./colour";
import { type Colours, resolve, type Scheme, type Theme } from "./themes";

export type Problem = {
  scheme: Scheme;
  /** The colour to change. */
  token: string;
  /** What fails, in words: "Secondary text on Panels". */
  what: string;
  /** How far: "3.1:1, needs 4.5:1". */
  how: string;
};

const SURFACES = ["s0", "s1", "s2", "s3", "s4"];
const STATES = ["accent", "warn", "ok", "danger"];
const CODE = ["kw", "ty", "str", "num", "fn", "attr"];

const NAMES: Record<string, string> = {
  page: "Window",
  s0: "Rail",
  s1: "Panels",
  s2: "Editor",
  s3: "Fields",
  s4: "Raised",
  sel: "Selection",
  text: "Text",
  "text-2": "Secondary text",
  "text-3": "Icons",
  accent: "Accent",
  warn: "Waiting",
  ok: "Done",
  danger: "Error",
  btn: "Button",
  "btn-h": "Button hover",
  kw: "Keywords",
  ty: "Types",
  str: "Strings",
  num: "Numbers",
  com: "Comments",
  fn: "Names",
  attr: "Attributes",
};
const tokenName = (token: string) => NAMES[token] ?? token;

/** The chroma of a project card's tint, as list/ProjectBlock.svelte draws it. */
export const CARD_TINT = 0.02;

type Rule = { token: string; on: (c: Colours) => Rgba[]; min: number; where: string };

/** Each foreground colour with the grounds it must stand out from. */
function rules(): Rule[] {
  const at = (c: Colours, names: string[]) => names.map((n) => parse(c[n]));
  const soft = (c: Colours, tone: string) => ["s0", "s1", "s2"].map((s) => over(parse(c[`${tone}-soft`]), parse(c[s])));
  const veiled = (c: Colours, veil: string) => ["s0", "s1", "s2"].map((s) => over(parse(c[veil]), parse(c[s])));
  const out: Rule[] = [];
  for (const t of ["text", "text-2", ...STATES])
    out.push({ token: t, on: (c) => at(c, SURFACES), min: 4.5, where: "the surfaces" });
  for (const t of STATES) out.push({ token: t, on: (c) => soft(c, t), min: 4.5, where: "its own tint" });
  for (const t of ["text", "text-2"]) {
    out.push({ token: t, on: (c) => at(c, ["sel", "btn"]), min: 4.5, where: "selections and buttons" });
    out.push({ token: t, on: (c) => [...veiled(c, "sel-focus"), ...veiled(c, "menu")], min: 4.5, where: "menus" });
  }
  // A project's card in the task list: the editor surface tinted with each project hue (list/ProjectBlock.svelte).
  const cards = (c: Colours) => HUES.map((hue) => tint(parse(c.s2), CARD_TINT, hue));
  for (const t of ["text", "text-2"]) out.push({ token: t, on: cards, min: 4.5, where: "project cards" });
  out.push({ token: "text-3", on: cards, min: 3, where: "project cards" });
  out.push({ token: "text", on: (c) => at(c, ["btn-h"]), min: 4.5, where: "Button hover" });
  out.push({ token: "text-3", on: (c) => at(c, ["s0", "s1", "s2"]), min: 3, where: "the panels" });
  out.push({ token: "com", on: (c) => at(c, ["s1", "s2"]), min: 4.5, where: "the editor" });
  for (const t of CODE) out.push({ token: t, on: (c) => at(c, ["s2"]), min: 4.5, where: "the editor" });
  return out;
}
const RULES = rules();

/** Lowest contrast of `token` against `grounds`. */
const worst = (c: Colours, token: string, grounds: Rgba[]) =>
  Math.min(...grounds.map((g) => ratio(parse(c[token]), g)));

const isDark = (c: Colours) => lightness(parse(c.s1)) < 50;

/** What fails in `scheme` of `theme`. */
function checkScheme(theme: Theme, scheme: Scheme): Problem[] {
  const c = resolve(theme, scheme);
  const out: Problem[] = [];
  for (const rule of RULES) {
    const value = worst(c, rule.token, rule.on(c));
    if (value < rule.min)
      out.push({
        scheme,
        token: rule.token,
        what: `${tokenName(rule.token)} on ${rule.where}`,
        how: `${value.toFixed(1)}:1, needs ${rule.min}:1`,
      });
  }
  const ink = ratio(parse(c["accent-ink"]), parse(c.accent));
  if (ink < 4.5)
    out.push({ scheme, token: "accent", what: "Text on accent buttons", how: `${ink.toFixed(1)}:1, needs 4.5:1` });
  for (const [a, b, kind] of cvdClashes(c))
    out.push({
      scheme,
      token: b,
      what: `${tokenName(a)} and ${tokenName(b)} look alike`,
      how: kind === "normal" ? "too close" : `too close for ${kind} eyes`,
    });
  return out;
}

export function checkTheme(theme: Theme): Problem[] {
  return [...checkScheme(theme, "dark"), ...checkScheme(theme, "light")];
}

/** Pairs of state colours closer than the eye tells apart, with the kind of eye. */
function cvdClashes(c: Colours): [string, string, string][] {
  const min = isDark(c) ? 18 : 10;
  const out: [string, string, string][] = [];
  for (let i = 0; i < STATES.length; i++)
    for (let j = i + 1; j < STATES.length; j++) {
      const [a, b] = [STATES[i] as string, STATES[j] as string];
      for (const [kind, m] of Object.entries(CVD))
        if (deltaE(simulate(parse(c[a]), m), simulate(parse(c[b]), m)) < min) {
          out.push([a, b, kind]);
          break;
        }
    }
  return out;
}

/** `theme` with each failing colour moved just enough to pass, in both schemes. */
export function fixTheme(theme: Theme): Theme {
  let out: Theme = { ...theme, dark: { ...theme.dark }, light: { ...theme.light } };
  for (const scheme of ["dark", "light"] as const) out = fixScheme(out, scheme);
  return out;
}

function fixScheme(theme: Theme, scheme: Scheme): Theme {
  const own = theme[scheme];
  const c = () => resolve(theme, scheme);
  const lighter = isDark(c());
  // Contrast first: each colour against every ground of every rule it has.
  // Again after a pass, as a moved accent tints the grounds (selection) of text.
  for (let pass = 0; pass < 3; pass++)
    for (const token of new Set(RULES.map((r) => r.token))) {
      const mine = RULES.filter((r) => r.token === token);
      const ok = (x: Rgba) => {
        const trial = resolve({ ...theme, [scheme]: { ...own, [token]: toHex(x) } }, scheme);
        return mine.every((r) => worst(trial, token, r.on(trial)) >= r.min);
      };
      const now = parse(c()[token]);
      if (!ok(now)) own[token] = toHex(nudge(now, lighter, ok));
    }
  // Then state colours that look alike: move the later one in lightness, keeping its contrast.
  for (let pass = 0; pass < 3; pass++) {
    const clash = cvdClashes(c())[0];
    if (!clash) break;
    const token = clash[1];
    const base = parse(c()[token]);
    const pass_ = (x: Rgba) => {
      const trial = resolve({ ...theme, [scheme]: { ...own, [token]: toHex(x) } }, scheme);
      const contrast = RULES.filter((r) => r.token === token).every((r) => worst(trial, token, r.on(trial)) >= r.min);
      return contrast && !cvdClashes(trial).some(([a, b]) => a === token || b === token);
    };
    const tries = [nudge(base, lighter, pass_), nudge(base, !lighter, pass_)].filter(pass_);
    const best = tries.sort((x, y) => deltaE(x, base) - deltaE(y, base))[0];
    if (!best) break;
    own[token] = toHex(best);
  }
  return theme;
}
