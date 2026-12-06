// A theme as a file (`*.ovra-theme.json`), for Export, Import and the
// agent's answer. Reading keeps only what a theme may hold: known colour
// tokens with colour values, a radius, a density, font names and a text
// size. Anything else in the file is left out, so a file can only ever
// change how Ovra looks.

import { builtIn, type Colours, type Density, isColour, PAPER, RADIUS_RANGE, TEXT_RANGE, type Theme } from "./themes";

const THEME_FORMAT = 1;
const MAX_BYTES = 64 * 1024;
const DENSITIES: Density[] = ["compact", "regular", "roomy"];

export type Read = { ok: true; theme: Theme } | { ok: false; why: string };

function colours(raw: unknown, scheme: "dark" | "light"): Colours {
  if (!raw || typeof raw !== "object") return {};
  const known = PAPER[scheme];
  return Object.fromEntries(
    Object.entries(raw as Record<string, unknown>)
      .map(([k, v]) => [k.replace(/^--/, ""), v] as const)
      .filter(([k, v]) => Object.hasOwn(known, k) && isColour(v))
      .map(([k, v]) => [k, (v as string).trim().toLowerCase()]),
  );
}

const inRange = (v: unknown, [lo, hi]: readonly [number, number]) =>
  typeof v === "number" && Number.isFinite(v) ? Math.min(hi, Math.max(lo, Math.round(v))) : undefined;

const fontName = (v: unknown) =>
  typeof v === "string" && v.length <= 200 && /^[\w\s,"'.-]+$/.test(v) ? v.trim() : undefined;

/** The theme in `text`, or why it is not one. */
export function readTheme(text: string): Read {
  if (text.length > MAX_BYTES) return { ok: false, why: "The file is larger than a theme can be." };
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return { ok: false, why: "The file is not a theme: it is not JSON." };
  }
  const theme = cleanTheme(raw);
  if (!theme) return { ok: false, why: "The file is not a theme." };
  const sets =
    Object.keys(theme.dark).length ||
    Object.keys(theme.light).length ||
    theme.base ||
    theme.radius !== undefined ||
    theme.density ||
    theme.font ||
    theme.codeFont ||
    theme.textSize !== undefined;
  if (!sets) return { ok: false, why: "The file has no colours or shapes of a theme." };
  return { ok: true, theme };
}

/** What of `raw` a theme may hold, or null when it is no object. */
export function cleanTheme(raw: unknown): Theme | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const r = raw as Record<string, unknown>;
  const dark = colours(r.dark, "dark");
  const light = colours(r.light, "light");
  const base = typeof r.base === "string" && builtIn(r.base) ? r.base : undefined;
  const theme: Theme = {
    id: typeof r.id === "string" ? r.id.slice(0, 80) : "",
    name: typeof r.name === "string" && r.name.trim() ? r.name.trim().slice(0, 60) : "My theme",
    dark,
    light,
  };
  if (base && base !== "paper") theme.base = base;
  const radius = inRange(r.radius, RADIUS_RANGE);
  if (radius !== undefined) theme.radius = radius;
  if (DENSITIES.includes(r.density as Density)) theme.density = r.density as Density;
  const font = fontName(r.font);
  if (font) theme.font = font;
  const code = fontName(r.code_font ?? r.codeFont);
  if (code) theme.codeFont = code;
  const size = inRange(r.text_size ?? r.textSize, TEXT_RANGE);
  if (size !== undefined) theme.textSize = size;
  return theme;
}

/** `theme` as the text of a theme file. */
export function writeTheme(theme: Theme): string {
  const out: Record<string, unknown> = { ovra_theme: THEME_FORMAT, name: theme.name };
  if (theme.base) out.base = theme.base;
  out.dark = theme.dark;
  out.light = theme.light;
  if (theme.radius !== undefined) out.radius = theme.radius;
  if (theme.density) out.density = theme.density;
  if (theme.font) out.font = theme.font;
  if (theme.codeFont) out.code_font = theme.codeFont;
  if (theme.textSize !== undefined) out.text_size = theme.textSize;
  return `${JSON.stringify(out, null, 2)}\n`;
}

/** A file name for `theme`: its name in lower case, dashes for the rest. */
export function themeFileName(theme: Theme): string {
  const stem = theme.name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");
  return `${stem || "theme"}.ovra-theme.json`;
}
